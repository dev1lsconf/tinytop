# Changelog

Todos los cambios notables de este proyecto se documentan en este archivo.

El formato se basa en [Keep a Changelog](https://keepachangelog.com/es/1.1.0/).

## [1.1.0](https://github.com/dev1lsconf/tinytop/compare/v1.0.6...v1.1.0) (2026-11-19)

### Añadido
- `docs/PROPOSALS.md`: documento de propuestas de mejora (P1–P7 registradas y 10 nuevas, incluyendo mejoras de TUI) con principios, alcance y orden sugerido.
- Auth: `allow_query_token` en `[auth]` (por defecto `true`) y `TINYTOP_AUTH_ALLOW_QUERY_TOKEN` para controlar el uso del token por query string (`?token=`), permitiendo deshabilitarlo y aceptar solo cabeceras/panel Token.
- API: `/api/config` expone `notifications` (redactada) y `auth_allow_query_token`.
- Config: validación de host seguro para targets `tcp`/`ping`/`tls`.
- CI: verificación de dependencias con `cargo-audit` en el workflow de backend.

### Cambiado
- Dashboard: alcance fijo y aprobado de gráficos históricos — solo **CPU**, **memoria**, **red (RX/TX)** y **load average (1/5/15)**. Se eliminan gráficos/visualizaciones y endpoints/UI no aprobados (CPU vs memoria, latencia/disponibilidad/cert de targets, eventos/alertas por intervalo, `/api/insights`).
- Dashboard: mejora de layout/alineación y organización de tarjetas (estadísticas, extendidas, gráficas y datos).
- Seguridad/redacción: `/api/config` redacta también destinos/secretos de notificaciones (`telegram_chat_id`, `ntfy_url`, `ntfy_topic`, además de los existentes).
- Documentación y ejemplos: actualización de README/ADVANCED/ejemplos con alcance del dashboard, opciones de auth (`allow_query_token`) y redacción; contribución incluye `cargo audit`.

### Corregido
- Tests/UI: ajuste de expectativas e2e al conjunto real de targets.

### Notas de mantenimiento (esquema/migraciones)
- `migrations/20241202000002_extended_metrics.sql` conserva columnas/campos heredados no usados por el runtime actual (residuo tras la eliminación de métricas de temperatura y E/S de disco en 1.0.4): en `system_metrics` (`disk_read_bytes`, `disk_write_bytes`, `disk_read_bytes_per_sec`, `disk_write_bytes_per_sec`, `temp_celsius`) y en `system_metrics_rollup` (`temp_avg`, `temp_max`). La aplicación no los lee ni escribe; se mantienen para compatibilidad con bases ya migradas. No añadir nuevas dependencias en código sin una migración nueva y actualización de collector/DB/API/docs/tests.

## [1.0.6](https://github.com/dev1lsconf/tinytop/compare/v1.0.5...v1.0.6) (2026-11-16)


### Bug Fixes

* **collector:** add native system metrics for FreeBSD and NetBSD ([de6392c](https://github.com/dev1lsconf/tinytop/commit/de6392c27bde317b47e2e5759e6661ba62150193))

## [1.0.5] - 2026-11-15

### Añadido
- Dashboard: gráficos históricos de **Red (RX/TX)**, **Load average (1/5/15)**, **Swap** y **Disco** (además de CPU y Memoria), con datos de `/api/metrics/history`.

### Cambiado
- Dashboard: ejes Y y tooltips de CPU/Memoria/Swap/Disco muestran valores en porcentaje; se elimina `(%)` de los encabezados de las gráficas.
- Dashboard: selectores de **Rango** y **Auto-refresh** con estilo y alineación corregidos para la UI oscura.
- Dashboard: mejoras de layout/UI en la barra de controles y en la sección de históricos.


## [1.0.4] - 2026-11-15

### Añadido
- Notificaciones: soporte de webhooks entrantes de **Discord** (`discord.com/api/webhooks/...` y `discordapp.com/api/webhooks/...`) enviando el payload compatible `{"content": ...}` (se mantiene JSON genérico `{"text","alerts"}` para otros webhooks).

### Cambiado
- Rendimiento/memoria: runtime Tokio en un solo hilo (`current_thread`) y colector `sysinfo` en Linux limitado a CPU/memoria de procesos (top procesos) para reducir drásticamente el uso de RAM.
- Dashboard: tarjetas de métricas (sistema y extendidas) reestructuradas con layout uniforme y alineado.
- Despliegue Docker (`docker-compose`): intervalo por defecto 60 s, límites de recursos (memoria/CPU/PIDs) y rotación de logs.

### Eliminado
- Métricas de **temperatura** y **E/S de disco** (lectura/escritura y tasas) del colector, la base de datos/rollups, la API/exportación/Prometheus, la TUI y el dashboard, junto con la alerta/umbral de temperatura (`temp_celsius_warn`).

### Corregido
- Persistencia: `INSERT` de `system_metrics` alineado con el nuevo esquema (columnas/placeholders/binds), corrigiendo el fallo `20 values for 21 columns` que impedía guardar métricas tras la retirada de campos.


## [1.0.3] - 2026-11-15

### Corregido
- OpenBSD: `ping` usa `-w <segundos>` (en Linux se mantiene `-W`) para compatibilidad con `ping(8)` de OpenBSD.
- OpenBSD: detección de RAM usada con fallback a `vmstat -s` cuando `vm.uvmexp` no está disponible vía `sysctl`.

## [1.0.2] - 2026-11-14

### Corregido
- Build de release OpenBSD fijada a **OpenBSD 7.9** en CI (`vmactions/openbsd-vm`) para evitar incompatibilidades de ABI/sonames (p. ej. `ld.so: ... can't load library 'libc++abi.so.10.0'`) al ejecutar el binario en 7.9.

## [1.0.1] - 2026-11-14

### Corregido
- Colector de métricas nativo para **OpenBSD** (vía `sysctl`, `df`, `netstat`, `swapctl`, `ps`) para obtener CPU/RAM/disco/red/carga/swap/uptime/procesos/temperatura; el colector basado en `sysinfo` se mantiene sin cambios en Linux y otros sistemas.
- Documentación de instalación/configuración por plataforma (Linux, Docker, FreeBSD, OpenBSD, NetBSD), requisitos por arquitectura y troubleshooting de OpenBSD 7.9 (permisos/`db_path`, librerías/ABI).
- CI: workflow de smoke test en OpenBSD.

## [1.0.0] - 2026-11-13

> Primera versión estable (SemVer 1.0.0): API/configuración, instalación y documentación consolidadas.

### Añadido
- Modo **TUI** interactivo en terminal (`--tui`) con vistas de sistema/targets/alertas/eventos, métricas extendidas, sparklines de histórico y selección de rango/target.
- Flags de CLI `--help`/`-h`, `--version`/`-V`, `--config <PATH>`, `--check-config`.
- Métricas de sistema extendidas (best-effort): load average, swap, uptime, I/O de disco, temperatura y top de procesos.
- Checks de targets adicionales: `tcp`, `ping` y `tls` (con latencia y días de certificado, best-effort).
- Alertas e incidentes configurables (sistema/targets/latencia/cert) con historial y eventos, y notificaciones opcionales (webhook, Telegram, ntfy).
- API ampliada: `/api/alerts`, `/api/events`, `/api/export` (JSON/CSV), `/metrics` (Prometheus) y campos extendidos en métricas/config (redactada).
- Autenticación opcional (Bearer/`X-API-Key`/`?token=` o Basic) y recarga de configuración por `SIGHUP` (Unix).
- Rollups/downsampling de métricas e índices/migración `20241202000002_extended_metrics`.
- Dashboard web con métricas extendidas, alertas/eventos y exportación.
- Pruebas: integración de API (endpoints, auth/redacción, export/errores, Prometheus), cobertura de collector/probes y alertas, DB/rollups/retención y smoke e2e de la TUI en PTY.
- Empaquetado y distribución: release multi-arch con binarios Linux (x86_64, aarch64, musl) y *BSD, paquetes `.deb`/`.rpm`, imagen Docker multi-arch (amd64/arm64), plantillas Homebrew/AUR, unidad systemd y plantillas rc.d/notas para *BSD.
- Documentación operativa ampliada (`docs/ADVANCED.md`, ejemplos, notas de empaquetado y contribución).

### Cambiado
- Hardening de validaciones y comportamiento de API/config: coherencia de `max_history_hours`/`retention_hours` (acotada al cargar), validación de formato/target en exportación y respuestas JSON consistentes.
- Versión del proyecto y artefactos actualizada a `1.0.0`.

## [0.1.0] - 2026-11-13

> Bump MENOR (SemVer): nuevas funcionalidades compatibles con versiones anteriores.

### Añadido
- Modo **TUI** interactivo en terminal (`--tui`) con vistas de sistema/targets/alertas/eventos, métricas extendidas, sparklines de histórico y selección de rango/target.
- Flags de CLI `--help`/`-h`, `--version`/`-V`, `--config <PATH>`, `--check-config`.
- Métricas de sistema extendidas (best-effort): load average, swap, uptime, I/O de disco, temperatura y top de procesos.
- Checks de targets adicionales: `tcp`, `ping` y `tls` (con latencia y días de certificado, best-effort).
- Alertas e incidentes configurables (sistema/targets/latencia/cert) con historial y eventos, y notificaciones opcionales (webhook, Telegram, ntfy).
- API ampliada: `/api/alerts`, `/api/events`, `/api/export` (JSON/CSV), `/metrics` (Prometheus) y campos extendidos en métricas/config (redactada).
- Autenticación opcional (Bearer/`X-API-Key`/`?token=` o Basic) y recarga de configuración por `SIGHUP` (Unix).
- Rollups/downsampling de métricas e índices/migración `20241202000002_extended_metrics`.
- Dashboard web con métricas extendidas, alertas/eventos y exportación.
- Pruebas de integración de API y de componentes (alertas/rollups/auth/config), refactor a biblioteca, `CONTRIBUTING.md` y documentación ampliada.
- Release multi-arch y empaquetado nativo: binarios Linux (x86_64, aarch64, musl) y *BSD, imagen Docker multi-arch (amd64/arm64) y artefactos .deb/.rpm.

## [0.0.5] - 2026-11-13

(versión intermedia consolidada en 0.1.0)

### Añadido
- Modo **TUI** interactivo en terminal (`--tui`) con vistas de sistema/targets/alertas/eventos, métricas extendidas, sparklines de histórico y selección de rango/target.
- Flags de CLI `--help`/`-h`, `--version`/`-V`, `--config <PATH>`, `--check-config`.
- Métricas de sistema extendidas (best-effort): load average, swap, uptime, I/O de disco, temperatura y top de procesos.
- Checks de targets adicionales: `tcp`, `ping` y `tls` (con latencia y días de certificado, best-effort).
- Alertas e incidentes configurables (sistema/targets/latencia/cert) con historial y eventos, y notificaciones opcionales (webhook, Telegram, ntfy).
- API ampliada: `/api/alerts`, `/api/events`, `/api/export` (JSON/CSV), `/metrics` (Prometheus) y campos extendidos en métricas/config (redactada).
- Autenticación opcional (Bearer/`X-API-Key`/`?token=` o Basic) y recarga de configuración por `SIGHUP` (Unix).
- Rollups/downsampling de métricas e índices/migración `20241202000002_extended_metrics`.
- Dashboard web con métricas extendidas, alertas/eventos y exportación; TUI enriquecida.
- Pruebas de integración de API, refactor a biblioteca, `CONTRIBUTING.md` y documentación ampliada.
- Release multi-arch: binarios Linux (x86_64, aarch64, musl) y *BSD, e imagen Docker multi-arch (amd64/arm64).

## [0.0.4] - 2026-11-13

### Añadido
- Soporte de plataforma para **sistemas *BSD** (FreeBSD, OpenBSD, NetBSD, DragonFlyBSD) vía `sysinfo`, manteniendo Linux.
- Artefactos de release para *BSD (tarballs `freebsd`/`openbsd`/`netbsd` x86_64) generados y publicados por el workflow de release.
- Sección de compatibilidad en el README (artefactos oficiales y compilación desde código en plataformas soportadas).

### Cambiado
- Colector de disco: excluye pseudo-filesystems adicionales presentes en *BSD/Linux (`procfs`, `devfs`, `fdescfs`, `linprocfs`, `linsysfs`, `nullfs`) para contabilizar solo almacenamiento real.
- Versión del proyecto actualizada a `0.0.4`.

### Corregido
- Pruebas de base de datos: uso de `std::env::temp_dir()` en lugar de `/tmp` fijo para mayor portabilidad.

## [0.0.3] - 2026-11-13

### Añadido
- `CHANGELOG.md` y archivo `LICENSE` (MIT).
- Workflow de release con `workflow_dispatch` para publicar desde un tag existente.
- Documentación de releases y paquete de contenedor (GHCR) en el README.

### Cambiado
- Versión del proyecto actualizada a `0.0.3`.
- Colector de sistema: reutiliza estado de `sysinfo` (`System`/`Disks`/`Networks`) entre ciclos con refrescos incrementales y línea base de CPU para menor sobrecarga.
- Refactors de estilo compatibles con Rust 2024 (correcciones `clippy::collapsible_if`).

## [0.0.2] - 2026-11-13

### Añadido
- Configuración `bind` y `max_history_hours` con validación reforzada.
- Cabeceras de seguridad HTTP y migraciones SQLite integradas con pragmas de bajo coste.
- Workflow automático de release/publicación de paquete y badge de CI.

### Cambiado
- Cálculo de disco sobre filesystems reales con deduplicación por dispositivo.
- Sondeo de targets HTTP concurrente con cliente reutilizado y orden estable.
- Build `release` optimizado y actualización a Rust edition 2024.

### Corregido
- Conteos de disco inflados por pseudo-filesystems/bind mounts.

## [0.0.1] - 2026-11-12

### Añadido
- Versión inicial: métricas de sistema y targets HTTP, SQLite, API y dashboard web en un solo binario.
