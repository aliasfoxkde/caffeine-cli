# Quality status and delivery gates

Audit date: 2026-12-28. Product: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current state

- The Python `a0lite/` tree remains the behavioral oracle and standalone executable. Caffeine does not launch Python as a fallback.
- Installed Rust command surface still comes from the separately promoted 0.1.1 binary; PR #45 adds the broader command/API/ACP work. The Python `a0lite` install and state remain separate.
- Release `v0.1.0.11be3d634694b44e84ee61de2563932368031bd5` is the latest published release. Draft `v0.1.1.2d99ecfa86b85f0e0ed661ef3ba2fe3a8b5cf1a0` has Linux x86_64 binary/DEB, Windows x86_64, macOS x86_64/arm64, and SHA-256 assets. It remains a draft; it is not the current feature branch.
- The local Amortyx wrapper is separate from the official release and does not call the base CLI. Its loopback fixture passes; live checks from this host found Fedora `192.168.0.202:8082` refusing connections and T5500 `192.168.0.203:8082` timing out. Its setup-specific endpoints and use are documented in `src/STACK_ADAPTERS.md`.
- PR #45 (`analysis/rust-rewrite-gaps`, head `7778c6a`) is rebased onto current main `7de82d4`. CI run `52213474031` passed Rust checks (format, tests, Clippy, optimized release build), Python 3.12/3.13, and Windows path contracts; CodeQL run `52213474035` passed all languages. The PR is mergeable. Merge and promotion remain open.
- The 35-row Python command inventory maps 22 commands to native code and documents 13 retirements. This mapping is not behavioral parity: exact success/error/side-effect fixtures remain open.
- Personal `.env` values support redacted show/get, bounded stdin-only set, and forget with locked private writes. Full Python config precedence and error parity remain open.
- Plugin discovery and Python conversion inspection are read-only. Native plugin execution and capability-bearing workers are not implemented. The native runtime does not yet provide Amortyx dynamic routing or OpenCodifier decision calls.
- The measured `pipe --check` dispatch benchmark ran 50 interleaved source/release pairs. Python p50/p95 were 171.674/192.150 ms with 28,876 KiB peak RSS; Rust was 3.348/4.024 ms with 9,364 KiB peak RSS. That is 51.3x median dispatch speed and 67.6% lower peak RSS on this no-model command only. It is not an agent-task speedup claim.

## Verification observed for the active branch

- Python oracle: `uv run python -m unittest discover -t . tests` — 100 tests passed.
- Rust format, tests, Clippy, and optimized locked release build — passed in PR #45 CI run `52213474031`.
- Python 3.12/3.13 and Windows path contract — passed in CI run `52213474031`.
- CodeQL Rust, Python, and Actions — passed in run `52213474035`.
- The local Harness a0lite profiles require the canonical checkout root and reject the nested feature worktree. GitHub PR CI is the observed validation for this branch; no direct Cargo build bypass was used.

Rust profiles must run through backend-fixed. If local resource admission blocks them, keep the check marked blocked and use PR CI; do not build around the Harness lease or report an unrun check as passing.

## Gaps in delivery order

| Priority | Work | Acceptance evidence |
|---|---|---|
| P0 | Merge and promote PR #45 after all required checks complete. | Review the rebased diff, obtain green required checks, merge, then install/promote a separately versioned binary and smoke-test its documented commands. |
| P0 | Finish proof for new CLI/API/ACP/command paths. | CI currently covers extensive process/parity fixtures, auth, persistence, cancellation, and errors. Remaining API disconnect/shutdown and complete malformed/oversized/concurrency matrix needs explicit coverage and operator smoke tests. |
| P1 | Close parity for each of the 35 Python command rows. | Every retained command has differential tests for args, stdout/stderr, exit code, errors and state; each retirement has a tested replacement or documented AI/safety rationale. |
| P1 | Complete config and persistence parity. | Differential fixtures cover precedence, malformed files, environment, symlinks, locking, permissions, interrupted writes, and recovered chat state. |
| P1 | Harden API/ACP operations. | API concurrency and request limits, session isolation, cancellation/disconnect behavior, stdio purity, and shutdown are tested. API request-scoped cancellation and client-disconnect behavior remain unverified. |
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

