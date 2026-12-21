# Project structure

| Path | Owner and purpose |
|---|---|
| `src/` | Caffeine-cli Rust runtime and Rust-specific contracts. `main.rs` is the entry point; `lib.rs` exports runtime modules including agent turns, provider/model selection, terminal, config, and atomic persistence boundaries. |
| `a0lite/` | Retained A0 Lite Python behavioral reference. Do not treat it as Caffeine-cli product architecture or update it wholesale from A0 Lite. |
| `tests/` | Python reference contracts, Rust process-level parity fixtures, and opt-in benchmarks. |
| `docs/` | Project map, conventions, agent workflow, delivery/quality plans, command parity inventory, and upstream audit. |
| `.github/workflows/` | Pull-request CI and official platform releases from verified commit tags. |
| `.a0lite/`, `bin/` | Repo-backed Python reference config, retained Python launcher, and standalone direct Fedora/T5500 `caffeine-amortyx` wrapper. |
| `Cargo.toml`, `Cargo.lock` | Rust package metadata, runtime dependencies and release profile. |
| `pyproject.toml`, `uv.lock` | Python reference test environment; not the Caffeine-cli release package. |
| `wiki` Git remote | User-facing GitHub Wiki. `_Sidebar.md` and `_Footer.md` control navigation and footer. |

New runtime areas should live under `src/` and get a module owner in `src/AGENTS.md`. Add a subdirectory and child `AGENTS.md` only when it becomes a durable domain boundary.
