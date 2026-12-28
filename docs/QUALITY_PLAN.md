# Quality status and delivery gates

Audit date: 2026-12-28. Product: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current state

- The Python `a0lite/` tree remains the behavioral oracle and standalone executable. Caffeine does not launch Python as a fallback.
- Published Rust command surface: version/help/status, provider/model selection, JSON config, ask/chat, MCP stdio, and `pipe --check`. The current installed binary reports version 0.1.1 and is installed separately from `a0lite`.
- Release `v0.1.0.11be3d634694b44e84ee61de2563932368031bd5` is the latest published release. Draft `v0.1.1.2d99ecfa86b85f0e0ed661ef3ba2fe3a8b5cf1a0` has Linux x86_64 binary/DEB, Windows x86_64, macOS x86_64/arm64, and SHA-256 assets. It remains a draft; it is not the current feature branch.
- The local Amortyx wrapper is separate from the official release and does not call the base CLI. Its setup-specific endpoints and use are documented in `src/STACK_ADAPTERS.md`.
- The active `analysis/rust-rewrite-gaps` branch adds native command families, API, ACP, and shared runtime work, rebased onto current main. It has not passed its full Rust verification.
- The 35-row Python command inventory maps 22 commands to native code and documents 13 retirements. This mapping is not behavioral parity: exact success/error/side-effect fixtures remain open.
- Personal `.env` values support redacted show/get, bounded stdin-only set, and forget with locked private writes. Full Python config precedence and error parity remain open.
- Plugin discovery and Python conversion inspection are read-only. Native plugin execution and capability-bearing workers are not implemented. The native runtime does not yet provide Amortyx dynamic routing or OpenCodifier decision calls.
- The measured `pipe --check` dispatch benchmark ran 50 interleaved source/release pairs. Python p50/p95 were 171.674/192.150 ms with 28,876 KiB peak RSS; Rust was 3.348/4.024 ms with 9,364 KiB peak RSS. That is 51.3x median dispatch speed and 67.6% lower peak RSS on this no-model command only. It is not an agent-task speedup claim.

## Verification observed for the active branch

- Python oracle: `uv run python -m unittest discover -t . tests` — 100 tests passed.
- Rust format: managed Harness `cargo-fmt` — passed after formatting.
- Rust tests: managed Harness `cargo-test` — stopped by the storage guard because free space fell below the required 40 GiB. GitHub PR #45 Rust tests passed.
- Clippy: PR #45 found one dead `ProviderMessage` enum after provider cancellation moved to the shared cancellable client; the unused enum has been removed and Clippy must be rerun.
- Release build: not yet verified against the active branch. Windows path contract and Python 3.12/3.13 passed in PR #45; CodeQL was still running at this audit update.

Rust profiles must run through backend-fixed. If local resource admission blocks them, keep the check marked blocked and use PR CI; do not build around the Harness lease or report an unrun check as passing.

## Gaps in delivery order

| Priority | Work | Acceptance evidence |
|---|---|---|
| P0 | Integrate the active branch with current `main`, retaining existing cancellation/provider/config changes. | Conflict-reviewed merge; format, tests, Clippy and release build pass in Harness or PR CI. |
| P0 | Prove new CLI/API/ACP/command paths. | Isolated process tests cover success, malformed input, auth denial, bounded frames, cancellation, persistence, and errors; status/help agree with behavior. |
| P1 | Close parity for each of the 35 Python command rows. | Every retained command has differential tests for args, stdout/stderr, exit code, errors and state; each retirement has a tested replacement or documented AI/safety rationale. |
| P1 | Complete config and persistence parity. | Differential fixtures cover precedence, malformed files, environment, symlinks, locking, permissions, interrupted writes, and recovered chat state. |
| P1 | Harden API/ACP operations. | API concurrency and request limits, session isolation, cancellation/disconnect behavior, stdio purity, and shutdown are tested. API request cancellation is currently absent. |
| P1 | Finish extension safety. | Declarative rules load deterministically; executable plugins stay disabled until approvals, capability broker, OS isolation and resource limits are implemented and tested. |
| P1 | Finish stack routing. | Amortyx/OpenCodifier routes have typed selection/failure outcomes and fixture coverage; no silent provider switch. |
| P2 | Prove performance and reliability. | Reproducible same-task campaign reports task success, latency distributions, RSS, CPU, binary size, and provider wait separately. |
| P2 | Release and platform readiness. | Smoke-test each advertised artifact on its target, verify checksums/provenance, and publish only after release claims match tested capabilities. |

## Release and parity rules

1. Keep Cargo versions three-part SemVer; use `v<semver>.<full-commit-hash>` tags.
2. Keep the official release free of setup-specific `caffeine-amortyx` assets.
3. Keep Python and Rust state isolated; do not overwrite the existing `a0lite` installation or data.
4. Do not call a command implemented from parsing or a happy-path mock alone. Do not claim full parity from command-name coverage.
5. Do not claim 10x end-to-end performance from `pipe --check`; measure the named path and identical task outcomes.
6. Keep mobile/browser as authenticated service clients with reduced capabilities until their platform-specific security and runtime contracts are verified.

See [EXECUTION_PLAN.md](EXECUTION_PLAN.md) for phases and [COMMAND_PARITY.json](COMMAND_PARITY.json) for per-command state.

