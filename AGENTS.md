# AGENTS.md

## Build & verify

```powershell
cargo check          # fast compile check
cargo build          # full build
cargo test           # 2 unit tests (expression.rs only)
```

No CI, no toolchain lock, no `rustfmt.toml` / `clippy.toml`.

## Pre-existing warnings

`cargo check` produces ~123 warnings (dead code, unused imports) and `cargo clippy` produces ~140. These are pre-existing — do not fix them unless asked. Do not run `cargo fmt` unless asked (the codebase is not formatted).

## Project structure

Single binary crate (`cw4py`), no workspace. Entry: `src/main.rs`.

| Directory | Purpose |
|---|---|
| `src/controllers/` | Axum HTTP route handlers (REST + Redfish 1.6.0) |
| `src/models/` | Domain logic: sensors, plugins, Modbus, PID, alarms, pumps, lights |
| `src/config/` | `FileStore` — YAML config with default+override merge |
| `configuration/` | Runtime YAML configs (6 domains, each with `default.yaml` + `config.yaml`) |
| `logs/` | Rotating app log (`app.log.YYYY-MM-DD`) + alarm/data subdirs |
| `static_resources/` | Referenced by axum `ServeDir` fallback — may not exist |

## Logging

`init_logging()` in `main.rs` uses `tracing-subscriber` with **per-layer filters**:

- **File** (`logs/app.log`, daily rotation): `warn` level only (no info)
- **Stdout**: `info` level (overridable via `RUST_LOG` env var)

Requires `use tracing_subscriber::Layer;` for `.with_filter()`.

## Conventions

- Comments and user-facing strings are in Chinese. Do not translate them.
- Global state is in `src/state.rs` via `once_cell::sync::Lazy` (17 globals).
- Configuration merge: `config.yaml` overrides `default.yaml` per domain.
- Modbus TCP server is custom (raw socket + MBAP), not a library. It has write interceptors for config validation.

## Known quirks

- Many subsystems are stubs/WIP (`PumpManager` rotation, `ControlModeManager` auto-switch, `TimeZoneClock`).
- `src/controllers/cdu.rs:78` has a history data endpoint that notes "needs InfluxDB" — unimplemented.
- modbus RTU/serial is declared unsupported due to tokio-modbus 0.13 limitations.
- No `rust-toolchain.toml` — uses whatever Rust is on the system (last built with 1.91.0).
