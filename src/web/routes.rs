use axum::{
    Json, Router,
    extract::{ConnectInfo, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;

use crate::web::AppState;

#[derive(Deserialize)]
struct HistoryParams {
    target: Option<String>,
    range: Option<i64>,
    format: Option<String>,
}

#[derive(Deserialize)]
struct ListParams {
    status: Option<String>,
    limit: Option<i64>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(serve_index))
        .route("/static/app.css", get(serve_app_css))
        .route("/static/app.js", get(serve_app_js))
        .route("/static/vendor/chart.umd.min.js", get(serve_chart_js))
        .route("/api/health", get(health))
        .route("/api/metrics/latest", get(latest))
        .route("/api/metrics/history", get(history))
        .route("/api/targets/summary", get(targets_summary))
        .route("/api/config", get(get_config))
        .route("/api/alerts", get(list_alerts))
        .route("/api/events", get(list_events))
        .route("/api/export", get(export_data))
        .route("/metrics", get(prometheus_metrics))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("geolocation=(), microphone=(), camera=()"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; font-src 'self' data:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
        ),
    );
    res
}

fn auth_is_required(cfg: &crate::config::Config) -> bool {
    cfg.auth
        .as_ref()
        .and_then(|a| a.token.as_ref())
        .map(|t| !t.is_empty())
        .unwrap_or(false)
        || cfg
            .auth
            .as_ref()
            .map(|a| a.basic_user.is_some() && a.basic_password.is_some())
            .unwrap_or(false)
}

async fn auth_middleware(
    State(state): State<AppState>,
    connect: Option<ConnectInfo<SocketAddr>>,
    req: Request,
    next: Next,
) -> Response {
    let cfg = state.cfg.read().await.clone();
    let path = req.uri().path().to_string();
    let required = auth_is_required(&cfg);
    if !required {
        return next.run(req).await;
    }
    // allow health unauth if configured
    if path == "/api/health"
        && cfg
            .auth
            .as_ref()
            .map(|a| a.allow_health_unauth)
            .unwrap_or(true)
    {
        return next.run(req).await;
    }
    // static vendor/js/css used by UI - allow (UI will prompt/fail on API calls) but better allow same-origin assets
    if path.starts_with("/static/") || path == "/" {
        return next.run(req).await;
    }
    let headers = req.headers();
    if is_authorized(headers, req.uri().query(), &cfg) {
        return next.run(req).await;
    }
    let peer = connect.map(|ConnectInfo(addr)| addr.ip());
    let key = format!(
        "authfail:{}",
        crate::web::rate_limit::client_key(peer, headers)
    );
    if !state.auth_fail_limiter.allow(&key) {
        let mut res = api_error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many failed authentication attempts; retry later",
        );
        res.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return res;
    }
    let mut res = api_error(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "authentication required",
    );
    res.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer, Basic realm=\"tinytop\""),
    );
    res
}

/// Comparación en tiempo constante respecto al contenido (no corta al primer byte
/// distinto). La longitud sí es observable; los secretos comparados son tokens/credenciales.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_authorized(headers: &HeaderMap, query: Option<&str>, cfg: &crate::config::Config) -> bool {
    if let Some(auth) = &cfg.auth {
        if let Some(token) = &auth.token {
            if let Some(h) = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                && h.strip_prefix("Bearer ")
                    .map(|t| constant_time_eq(t.as_bytes(), token.as_bytes()))
                    .unwrap_or(false)
            {
                return true;
            }
            if let Some(h) = headers.get("x-api-key").and_then(|v| v.to_str().ok())
                && constant_time_eq(h.as_bytes(), token.as_bytes())
            {
                return true;
            }
            if auth.allow_query_token
                && let Some(q) = query
                && q.split('&').any(|p| {
                    p.strip_prefix("token=")
                        .map(|v| constant_time_eq(v.as_bytes(), token.as_bytes()))
                        .unwrap_or(false)
                })
            {
                return true;
            }
        }
        if let (Some(u), Some(pw)) = (&auth.basic_user, &auth.basic_password)
            && let Some(h) = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
            && let Some(b64) = h.strip_prefix("Basic ")
        {
            use base64::Engine;
            if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64)
                && let Ok(s) = String::from_utf8(decoded)
            {
                let expected = format!("{u}:{pw}");
                if constant_time_eq(s.as_bytes(), expected.as_bytes()) {
                    return true;
                }
            }
        }
    }
    false
}

async fn serve_index() -> impl IntoResponse {
    Html(include_str!("../../static/index.html"))
}

async fn serve_app_css() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../static/app.css"),
    )
}

async fn serve_app_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_str!("../../static/app.js"),
    )
}

async fn serve_chart_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_str!("../../static/vendor/chart.umd.min.js"),
    )
}

async fn health(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> impl IntoResponse {
    let runtime = state.runtime.read().await.clone();
    let db_ok = state.db.ping().await.is_ok();
    let shutting_down = state.is_shutting_down();
    let ready = db_ok && !shutting_down && runtime.last_collection_ok.unwrap_or(false);
    let status = if ready {
        "ok"
    } else if db_ok && !shutting_down {
        "starting"
    } else {
        "degraded"
    };
    let http = if ready || status == "starting" {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    // Con auth habilitada, una petición anónima solo llega aquí cuando health está exento.
    // En ese caso no exponemos `runtime` (db_path, errores, conteos): payload de sondeo mínimo.
    let cfg = state.cfg.read().await.clone();
    let expose_full = !auth_is_required(&cfg) || is_authorized(&headers, uri.query(), &cfg);
    let body = if expose_full {
        json!({"status":status,"ready":ready,"version":env!("CARGO_PKG_VERSION"),"db":{"ok":db_ok},"shutting_down":shutting_down,"runtime":runtime})
    } else {
        json!({"status":status,"ready":ready,"version":env!("CARGO_PKG_VERSION"),"db":{"ok":db_ok},"shutting_down":shutting_down})
    };
    (http, Json(body))
}

/// Percentil de rango/índice más cercano sobre una serie ya ordenada (nearest-rank aproximado).
fn percentile(sorted: &[f64], pct: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let n = sorted.len();
    let idx = (((pct / 100.0) * (n.saturating_sub(1)) as f64).round() as usize).min(n - 1);
    Some(sorted[idx])
}

#[derive(Deserialize)]
struct SummaryParams {
    range: Option<i64>,
}

async fn targets_summary(
    State(state): State<AppState>,
    Query(params): Query<SummaryParams>,
) -> impl IntoResponse {
    let cfg = state.cfg.read().await.clone();
    let max_range = cfg.max_history_hours.max(1).min(cfg.retention_hours as i64);
    let range = params.range.unwrap_or(24).clamp(1, max_range);

    let rows = match state.db.target_summaries(range).await {
        Ok(r) => r,
        Err(e) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "db_error",
                &e.to_string(),
            );
        }
    };
    let mut by_name: std::collections::HashMap<String, &crate::db::TargetSummaryRow> =
        rows.iter().map(|r| (r.target.clone(), r)).collect();

    let firing = state
        .db
        .list_alerts(Some("firing"), 1000)
        .await
        .unwrap_or_default();

    let mut summaries = Vec::with_capacity(cfg.targets.len());
    for t in &cfg.targets {
        let name = t.name.clone();
        let current_status = match state.db.latest_target(&name).await {
            Ok(Some(m)) => m.status,
            _ => "unknown".to_string(),
        };
        let firing_alerts = firing
            .iter()
            .filter(|a| a.source == format!("target:{name}"))
            .count() as i64;

        let latencies = state
            .db
            .target_latencies(&name, range)
            .await
            .unwrap_or_default();
        let p50 = percentile(&latencies, 50.0).map(|v| (v * 100.0).round() / 100.0);
        let p95 = percentile(&latencies, 95.0).map(|v| (v * 100.0).round() / 100.0);

        let (total, ok, failed, ratio, lavg, lmax, lmin, last_ts) = match by_name.remove(&name) {
            Some(r) => (
                r.total_checks,
                r.ok_checks,
                r.failed_checks,
                r.up_ratio,
                r.latency_avg_ms,
                r.latency_max_ms,
                r.latency_min_ms,
                r.last_timestamp.clone(),
            ),
            None => (0, 0, 0, 0.0, None, None, None, None),
        };

        summaries.push(json!({
            "target": name,
            "range_hours": range,
            "total_checks": total,
            "ok_checks": ok,
            "failed_checks": failed,
            "uptime_percent": (ratio * 10_000.0).round() / 100.0,
            "latency_avg_ms": lavg,
            "latency_max_ms": lmax,
            "latency_min_ms": lmin,
            "latency_p50_ms": p50,
            "latency_p95_ms": p95,
            "last_timestamp": last_ts,
            "current_status": current_status,
            "firing_alerts": firing_alerts,
        }));
    }

    (
        StatusCode::OK,
        Json(json!({"range_hours": range, "summaries": summaries})),
    )
        .into_response()
}

async fn latest(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = state.cfg.read().await.clone();
    let mut system = Value::Null;
    match state.db.latest_system().await {
        Ok(Some(row)) => {
            system = serde_json::to_value(&row).unwrap_or(Value::Null);
            if let Value::Object(ref mut m) = system {
                m.insert("type".into(), json!("system"));
            }
        }
        Ok(None) => {}
        Err(e) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "db_error",
                &e.to_string(),
            );
        }
    }
    let mut targets = Vec::with_capacity(cfg.targets.len());
    for t in &cfg.targets {
        match state.db.latest_target(&t.name).await {
            Ok(Some(row)) => { let mut v = serde_json::to_value(&row).unwrap_or(Value::Null); if let Value::Object(ref mut m)=v { m.insert("type".into(), json!("target")); m.insert("name".into(), json!(row.target)); } targets.push(v); }
            Ok(None) => targets.push(json!({"type":"target","name":t.name,"kind":t.kind.clone().unwrap_or_else(||"generic".into()),"url":t.url,"status":"unknown","latency_ms":Value::Null,"http_requests":Value::Null,"detail":"no data yet","timestamp":Value::Null,"check_type":t.check_type,"cert_days_left":Value::Null})),
            Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "db_error", &e.to_string()),
        }
    }
    (
        StatusCode::OK,
        Json(json!({"system":system,"targets":targets})),
    )
        .into_response()
}

async fn history(
    State(state): State<AppState>,
    Query(params): Query<HistoryParams>,
) -> impl IntoResponse {
    let cfg = state.cfg.read().await.clone();
    let target = params.target.unwrap_or_else(|| "system".into());
    let max_range = cfg.max_history_hours.max(1).min(cfg.retention_hours as i64);
    let range = params.range.unwrap_or(24).clamp(1, max_range);
    if target.trim().is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "target must not be empty",
        );
    }
    if target == "system" {
        return match state.db.system_history_points(range).await {
            Ok(points) => {
                let downsampled = points
                    .first()
                    .map(|p| p.origin == "rollup")
                    .unwrap_or(false);
                let bucket_seconds = points.iter().find_map(|p| p.bucket_seconds);
                (
                    StatusCode::OK,
                    Json(json!({
                        "target":"system",
                        "range_hours":range,
                        "downsampled": downsampled,
                        "bucket_seconds": bucket_seconds,
                        "points": points
                    })),
                )
                    .into_response()
            }
            Err(e) => api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "db_error",
                &e.to_string(),
            ),
        };
    }
    if !cfg.targets.iter().any(|t| t.name == target) {
        return api_error(
            StatusCode::NOT_FOUND,
            "target_not_found",
            &format!("unknown target: {target}"),
        );
    }
    match state.db.target_history_points(&target, range).await {
        Ok(points) => {
            let downsampled = points
                .first()
                .map(|p| p.origin == "rollup")
                .unwrap_or(false);
            let bucket_seconds = points.iter().find_map(|p| p.bucket_seconds);
            (
                StatusCode::OK,
                Json(json!({
                    "target":target,
                    "range_hours":range,
                    "downsampled": downsampled,
                    "bucket_seconds": bucket_seconds,
                    "points": points
                })),
            )
                .into_response()
        }
        Err(e) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            &e.to_string(),
        ),
    }
}

async fn get_config(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = state.cfg.read().await.clone();
    let redacted = cfg.redacted();
    (
        StatusCode::OK,
        Json(json!({
            "version": env!("CARGO_PKG_VERSION"), "bind": redacted.bind, "port": redacted.port, "db_path": redacted.db_path,
            "interval_seconds": redacted.interval_seconds, "retention_hours": redacted.retention_hours,
            "max_history_hours": redacted.max_history_hours, "request_timeout_secs": redacted.request_timeout_secs,
            "targets": redacted.targets, "alerts": redacted.alerts,
            "notifications": redacted.notifications,
            "auth_enabled": redacted.auth.as_ref().map(|a| a.token.is_some() || a.basic_user.is_some()).unwrap_or(false),
            "auth_allow_query_token": cfg.auth.as_ref().map(|a| a.allow_query_token).unwrap_or(false),
        })),
    )
}

async fn list_alerts(
    State(state): State<AppState>,
    Query(p): Query<ListParams>,
) -> impl IntoResponse {
    let limit = p.limit.unwrap_or(100).clamp(1, 1000);
    match state.db.list_alerts(p.status.as_deref(), limit).await {
        Ok(rows) => (StatusCode::OK, Json(json!({"alerts": rows}))).into_response(),
        Err(e) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            &e.to_string(),
        ),
    }
}

async fn list_events(
    State(state): State<AppState>,
    Query(p): Query<ListParams>,
) -> impl IntoResponse {
    let limit = p.limit.unwrap_or(100).clamp(1, 1000);
    match state.db.list_events(limit).await {
        Ok(rows) => (StatusCode::OK, Json(json!({"events": rows}))).into_response(),
        Err(e) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            &e.to_string(),
        ),
    }
}

async fn export_data(
    State(state): State<AppState>,
    Query(params): Query<HistoryParams>,
) -> impl IntoResponse {
    let cfg = state.cfg.read().await.clone();
    let target = params.target.unwrap_or_else(|| "system".into());
    let target = target.trim();
    if target.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "target must not be empty",
        );
    }
    let target = target.to_string();
    let max_range = cfg.max_history_hours.max(1).min(cfg.retention_hours as i64);
    let range = params.range.unwrap_or(24).clamp(1, max_range);
    let format = params.format.unwrap_or_else(|| "json".into());
    if !format.eq_ignore_ascii_case("json") && !format.eq_ignore_ascii_case("csv") {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_format",
            "format must be 'json' or 'csv'",
        );
    }
    if target == "system" {
        match state.db.export_system_history_points(range).await {
            Ok(points) => export_rows_system(points, &format),
            Err(e) => api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "db_error",
                &e.to_string(),
            ),
        }
    } else {
        if !cfg.targets.iter().any(|t| t.name == target) {
            return api_error(
                StatusCode::NOT_FOUND,
                "target_not_found",
                &format!("unknown target: {target}"),
            );
        }
        match state.db.export_target_history_points(&target, range).await {
            Ok(points) => export_rows_target(&target, points, &format),
            Err(e) => api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "db_error",
                &e.to_string(),
            ),
        }
    }
}

fn export_rows_system(points: Vec<crate::db::SystemHistoryPoint>, format: &str) -> Response {
    if format.eq_ignore_ascii_case("csv") {
        let mut out = String::from(
            "timestamp,origin,bucket_seconds,samples,cpu_percent,mem_used_percent,disk_used_percent,load1,swap_used_percent,net_rx_bps,net_tx_bps\n",
        );
        for p in points {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{}\n",
                p.timestamp,
                p.origin,
                p.bucket_seconds.map(|v| v.to_string()).unwrap_or_default(),
                p.samples.map(|v| v.to_string()).unwrap_or_default(),
                p.cpu_percent,
                p.mem_used_percent,
                p.disk_used_percent,
                p.load1.map(|v| v.to_string()).unwrap_or_default(),
                p.swap_used_percent
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                p.net_rx_bytes_per_sec,
                p.net_tx_bytes_per_sec
            ));
        }
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            out,
        )
            .into_response()
    } else {
        let downsampled = points
            .first()
            .map(|p| p.origin == "rollup")
            .unwrap_or(false);
        let bucket_seconds = points.iter().find_map(|p| p.bucket_seconds);
        (
            StatusCode::OK,
            Json(json!({
                "target":"system",
                "downsampled": downsampled,
                "bucket_seconds": bucket_seconds,
                "points": points
            })),
        )
            .into_response()
    }
}
fn export_rows_target(
    target: &str,
    points: Vec<crate::db::TargetHistoryPoint>,
    format: &str,
) -> Response {
    if format.eq_ignore_ascii_case("csv") {
        let mut out = String::from(
            "timestamp,target,check_type,status,latency_ms,http_requests,cert_days_left,detail\n",
        );
        for r in points {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{}\n",
                r.timestamp,
                r.target,
                r.check_type.unwrap_or_default(),
                r.status.unwrap_or_default(),
                r.latency_ms.map(|v| v.to_string()).unwrap_or_default(),
                r.http_requests.map(|v| v.to_string()).unwrap_or_default(),
                r.cert_days_left.map(|v| v.to_string()).unwrap_or_default(),
                r.detail.unwrap_or_default().replace(',', ";")
            ));
        }
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            out,
        )
            .into_response()
    } else {
        let downsampled = points
            .first()
            .map(|p| p.origin == "rollup")
            .unwrap_or(false);
        let bucket_seconds = points.iter().find_map(|p| p.bucket_seconds);
        (
            StatusCode::OK,
            Json(json!({
                "target": target,
                "downsampled": downsampled,
                "bucket_seconds": bucket_seconds,
                "points": points
            })),
        )
            .into_response()
    }
}

async fn prometheus_metrics(State(state): State<AppState>) -> impl IntoResponse {
    let mut out = String::new();
    out.push_str(
        "# HELP tinytop_up Whether TinyTop is running.\n# TYPE tinytop_up gauge\ntinytop_up 1\n",
    );
    if let Ok(Some(s)) = state.db.latest_system().await {
        macro_rules! g {
            ($name:expr,$help:expr,$val:expr) => {
                out.push_str(&format!(
                    "# HELP {} {}\n# TYPE {} gauge\n{} {}\n",
                    $name, $help, $name, $name, $val
                ));
            };
        }
        g!("tinytop_cpu_percent", "CPU percent", s.cpu_percent);
        g!(
            "tinytop_mem_used_percent",
            "Memory used percent",
            s.mem_used_percent
        );
        g!(
            "tinytop_disk_used_percent",
            "Disk used percent",
            s.disk_used_percent
        );
        g!(
            "tinytop_net_rx_bytes_per_sec",
            "Network RX bytes/sec",
            s.net_rx_bytes_per_sec
        );
        g!(
            "tinytop_net_tx_bytes_per_sec",
            "Network TX bytes/sec",
            s.net_tx_bytes_per_sec
        );
        if let Some(v) = s.load1 {
            g!("tinytop_load1", "Load average 1m", v);
        }
        if let Some(v) = s.swap_used_percent {
            g!("tinytop_swap_used_percent", "Swap used percent", v);
        }
    }
    let cfg = state.cfg.read().await.clone();
    for t in &cfg.targets {
        if let Ok(Some(m)) = state.db.latest_target(&t.name).await {
            let up = if matches!(m.status.as_str(), "up" | "ok") {
                1
            } else {
                0
            };
            out.push_str(&format!(
                "tinytop_target_up{{name=\"{}\",check_type=\"{}\"}} {}\n",
                esc_label(&t.name),
                esc_label(m.check_type.as_deref().unwrap_or("http")),
                up
            ));
            if let Some(lat) = m.latency_ms {
                out.push_str(&format!(
                    "tinytop_target_latency_ms{{name=\"{}\"}} {}\n",
                    esc_label(&t.name),
                    lat
                ));
            }
            if let Some(days) = m.cert_days_left {
                out.push_str(&format!(
                    "tinytop_target_cert_days_left{{name=\"{}\"}} {}\n",
                    esc_label(&t.name),
                    days
                ));
            }
        }
    }
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.1.0; charset=utf-8",
        )],
        out,
    )
}
fn esc_label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

fn api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}
