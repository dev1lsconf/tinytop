use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct RateLimiter {
    inner: Mutex<HashMap<String, Window>>,
    limit: u32,
    window: Duration,
}

#[derive(Debug, Clone)]
struct Window {
    started: Instant,
    count: u32,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            limit: limit.max(1),
            window,
        }
    }

    /// Returns true when request is allowed, false when it should be rejected.
    pub fn allow(&self, key: &str) -> bool {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = Instant::now();
        // Opportunistic cleanup to keep the map bounded.
        if guard.len() > 2048 {
            guard.retain(|_, w| now.duration_since(w.started) <= self.window);
        }
        let entry = guard.entry(key.to_string()).or_insert(Window {
            started: now,
            count: 0,
        });
        if now.duration_since(entry.started) > self.window {
            entry.started = now;
            entry.count = 0;
        }
        if entry.count >= self.limit {
            return false;
        }
        entry.count += 1;
        true
    }
}

/// Clave de cliente para el limitador de auth.
///
/// `peer` es la IP TCP real de la conexión (`ConnectInfo`). Las cabeceras
/// `X-Forwarded-For`/`X-Real-IP` solo se aceptan cuando el peer es un proxy
/// local/privado (proxy inverso en el host o red interna); si no, las controla el
/// propio cliente y se ignoran para evitar que rotarlas bypasee el límite.
pub fn client_key(peer: Option<IpAddr>, headers: &axum::http::HeaderMap) -> String {
    if let Some(ip) = peer {
        if !is_trusted_proxy(ip) {
            return ip.to_string();
        }
        // Proxy confiable (loopback / red privada): X-Real-IP lo fija el proxy al
        // cliente real; si no, usamos el último salto de XFF (el que añade el proxy).
        if let Some(v) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            let first = v.split(',').next().unwrap_or("").trim();
            if let Ok(parsed) = first.parse::<IpAddr>() {
                return parsed.to_string();
            }
            if !first.is_empty() {
                return first.chars().take(64).collect();
            }
        }
        if let Some(v) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            let last = v.split(',').next_back().unwrap_or("").trim();
            if let Ok(parsed) = last.parse::<IpAddr>() {
                return parsed.to_string();
            }
            if !last.is_empty() {
                return last.chars().take(64).collect();
            }
        }
        return ip.to_string();
    }

    // Sin peer TCP (p. ej. pruebas con `oneshot`): caer al comportamiento por cabeceras.
    forwarded_or_unknown(headers)
}

fn forwarded_or_unknown(headers: &axum::http::HeaderMap) -> String {
    for name in ["x-forwarded-for", "x-real-ip"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            let first = v.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                if let Ok(ip) = first.parse::<IpAddr>() {
                    return ip.to_string();
                }
                // Keep a bounded opaque key if it's not a plain IP.
                return first.chars().take(64).collect();
            }
        }
    }
    "unknown".to_string()
}

/// Direcciones desde las que tiene sentido confiar en cabeceras de proxy:
/// loopback y rangos privados/enlace-local (proxy inverso en el host o red interna).
fn is_trusted_proxy(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || o[0] == 10
                || (o[0] == 172 && (o[1] >= 16 && o[1] <= 31))
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 169 && o[1] == 254)
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            v6.is_loopback()
                || (s[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn headers_with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            let name = axum::http::HeaderName::try_from(*k).expect("valid header name");
            let value = axum::http::HeaderValue::from_str(v).expect("valid header value");
            h.insert(name, value);
        }
        h
    }

    #[test]
    fn allows_up_to_limit_then_blocks_until_window_resets() {
        let rl = RateLimiter::new(2, Duration::from_millis(50));
        assert!(rl.allow("a"));
        assert!(rl.allow("a"));
        assert!(!rl.allow("a"));
        std::thread::sleep(Duration::from_millis(60));
        assert!(rl.allow("a"));
    }

    #[test]
    fn keys_are_independent() {
        let rl = RateLimiter::new(1, Duration::from_secs(60));
        assert!(rl.allow("a"));
        assert!(!rl.allow("a"));
        assert!(rl.allow("b"));
    }

    #[test]
    fn public_peer_ignores_spoofed_forwarded_headers() {
        let peer = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 1)));
        let h = headers_with(&[("x-forwarded-for", "1.2.3.4"), ("x-real-ip", "5.6.7.8")]);
        assert_eq!(client_key(peer, &h), "203.0.113.1");

        // Distintas cabeceras falseadas con el mismo peer público -> misma clave/cubo.
        let h2 = headers_with(&[("x-forwarded-for", "9.9.9.9")]);
        assert_eq!(client_key(peer, &h2), "203.0.113.1");
    }

    #[test]
    fn loopback_proxy_uses_real_ip_headers() {
        let peer = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let h = headers_with(&[("x-real-ip", "203.0.113.55")]);
        assert_eq!(client_key(peer, &h), "203.0.113.55");

        // Sin X-Real-IP, toma el último salto de XFF (añadido por el proxy), no el primero.
        let h2 = headers_with(&[("x-forwarded-for", "1.2.3.4, 203.0.113.99")]);
        assert_eq!(client_key(peer, &h2), "203.0.113.99");

        // Un peer IPv6 ULA también se considera proxy local/privado.
        let peer6 = Some(IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1)));
        let h3 = headers_with(&[("x-real-ip", "203.0.113.77")]);
        assert_eq!(client_key(peer6, &h3), "203.0.113.77");
    }

    #[test]
    fn no_peer_falls_back_to_forwarded_headers() {
        let h = headers_with(&[("x-forwarded-for", "203.0.113.10")]);
        assert_eq!(client_key(None, &h), "203.0.113.10");
        assert_eq!(client_key(None, &HeaderMap::new()), "unknown");
    }
}
