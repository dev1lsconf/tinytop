# AGENT.md - Notas para agentes

## UI y pruebas E2E (Playwright)
- **Siempre** que se modifique la UI (HTML/CSS/JS del dashboard, `static/*`, layout, tarjetas, gráficos o interacciones visibles), se debe **revisar y actualizar las pruebas Playwright** (`tests/ui.spec.ts`, `playwright.config.ts`) y ejecutarlas/validarlas según corresponda. Los cambios de UI no se consideran completos sin revisión de e2e.
- **Layout de tarjetas/cards:** las tarjetas deben verse alineadas y “cuadradas” (misma altura/ancho dentro de cada fila de grid, sin huecos desparejos). Al quitar o agregar métricas (p. ej. swap/disco), ajustar la grilla (`.stats`, `.kv`, charts) para que las cards queden parejas y cubrirlo en Playwright (asserts de layout/alineación).
- Ejecutar/validar: e2e con Playwright (`npx playwright test` o el flujo de CI con servidor en marcha) además de `cargo test --all-targets` cuando aplique.

## Métricas persistidas y esquema (paridad obligatoria)
Al cambiar métricas del sistema/targets que se guardan en SQLite o que afectan el esquema:

- **Eliminar** métricas persistidas: (1) documentar compatibilidad en migraciones existentes (no alterar sentencias ya aplicadas salvo caso excepcional justificado) y anotar el residuo en `CHANGELOG.md` si aplica; (2) actualizar `src/db.rs` (structs `FromRow`, `SELECT`s, `INSERT`s, rollups, exports, `SystemHistoryPoint`/`TargetHistoryPoint`); (3) actualizar collector/lib (`src/collector.rs`, `src/lib.rs`) y cualquier alerta/umbral relacionado; (4) actualizar API/export/Prometheus si exponen campos (`src/web/routes.rs`); (5) actualizar TUI/dashboard si muestran esos datos (`src/tui.rs`, `static/*`) y sus pruebas; (6) actualizar tests Rust/Playwright; (7) verificar que no queden referencias huérfanas en `src/` (`rg`).
- **Agregar** métricas persistidas: nueva migración SQL en `migrations/` (SQLx), definir si entran en rollups/retención/exports, actualizar `src/db.rs`, collector/lib, API, UI si corresponde, docs y tests.

**Residuo histórico conocido:** `migrations/20241202000002_extended_metrics.sql` incluye columnas no usadas por el runtime actual (`system_metrics`: `disk_read_*`, `temp_celsius`; `system_metrics_rollup`: `temp_avg`, `temp_max`). Se mantienen por compatibilidad con bases ya migradas; no añadir dependencias en código a esos campos sin nueva migración y actualización completa.
