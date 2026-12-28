# Quality status and delivery gates

Audit date: 2026-12-28. Product: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current state

- The Python `a0lite/` tree remains the behavioral oracle and standalone executable. Caffeine does not launch Python as a fallback.
- PR #45 is merged to `main` as `5e65557e30aa6657fb46a0833d9ed4fde8ce2b49`. The v0.1.2 Linux artifact is installed side-by-side at `~/.local/share/caffeine-cli/releases/v0.1.2.5e65557e30aa6657fb46a0833d9ed4fde8ce2b49/caffeine`; `~/.local/bin/caffeine` points to it and `caffeine-v0.1.1` preserves the previous Rust install. Python `a0lite` and its state remain separate.
- Release `v0.1.0.11be3d634694b44e84ee61de2563932368031bd5` is the latest published release. Draft `v0.1.1.2d99ecfa86b85f0e0ed661ef3ba2fe3a8b5cf1a0` has Linux x86_64 binary/DEB, Windows x86_64, macOS x86_64/arm64, and SHA-256 assets. It remains a draft; it is not the current feature branch.
- The local Amortyx wrapper is separate from the official release and does not call the base CLI. Its loopback fixture passes; live checks from this host found Fedora `192.168.0.202:8082` refusing connections and T5500 `192.168.0.203:8082` timing out. Its setup-specific endpoints and use are documented in `src/STACK_ADAPTERS.md`.
- PR #45 merged successfully. CI run `52213871190` passed Rust checks (format, tests, Clippy, optimized release build), Python 3.12/3.13, and Windows path contracts; CodeQL run `52213871191` passed all languages; dependency review `52213871261` passed. One transient Python 3.12 ACP test failed on its first run and passed on rerun and in the full local Python 3.12 suite. The merged source is verified by these checks; full behavioral parity is still open.
- PR #47 (`71f394ec5660f4a89825905d8085767718b4430d`) hardens HTTP request framing: only HTTP/1.0 and HTTP/1.1 are accepted; duplicate headers, transfer encoding, invalid lengths, oversized headers/bodies, and truncated bodies have parser coverage. PR CI passed. This postdates the v0.1.2 tag, so it is not in that release artifact. The local Harness test job could not be admitted because shared-host I/O pressure blocked heavy jobs; it was canceled before start. PR CI is the verification for this change.
- The eight Dependabot PRs (#19–#23, #33, #43, #44) were reviewed and merged after all their CI and CodeQL checks passed; the Dependabot backlog is clear.
- The 35-row Python command inventory maps 22 commands to native code and documents 13 retirements. This mapping is not behavioral parity: exact success/error/side-effect fixtures remain open.
- Personal `.env` values support redacted show/get, bounded stdin-only set, and forget with locked private writes. Full Python config precedence and error parity remain open.
- Plugin discovery and Python conversion inspection are read-only. Native plugin execution and capability-bearing workers are not implemented. The native runtime does not yet provide Amortyx dynamic routing or OpenCodifier decision calls.
- The measured `pipe --check` dispatch benchmark ran 50 interleaved source/release pairs. Python p50/p95 were 171.674/192.150 ms with 28,876 KiB peak RSS; Rust was 3.348/4.024 ms with 9,364 KiB peak RSS. That is 51.3x median dispatch speed and 67.6% lower peak RSS on this no-model command only. It is not an agent-task speedup claim.
- A separate 31-run `help` startup benchmark on this host measured Python median/p95 146.799/164.359 ms and median sampled process-tree RSS 27,948 KiB; Rust v0.1.2 measured 1.859/2.374 ms and 436 KiB. Both returned exit 0 with stable output per runtime, but stdout differs, so this is a startup/dispatch comparison and not an output-parity test. The 1 ms RSS sampler can miss brief peaks; it is not an agent-task speedup claim.
- Tag `v0.1.2.5e65557e30aa6657fb46a0833d9ed4fde8ce2b49` is pushed. Release workflow `52214718082` has Linux and Windows builds passing; GitHub canceled both the Intel and Apple Silicon macOS jobs after 15 minutes queued, and draft staging was skipped. PR #50 now tests `macos-26-intel`, builds both macOS targets, and adds an exact-tag manual retry path; validate that runner before retrying v0.1.2. The Linux binary and DEB passed local smoke checks and were installed; final workflow SHA256 manifest verification and DEB install/removal testing remain pending. No official v0.1.2 release is published yet.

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
| P0 | Finish v0.1.2 release verification and stage the official draft. | Wait for macOS build, verify the final SHA256 manifest, smoke-test the assets, and inspect the staged draft. Publish after the repository's immutable-release setting is restored. |
| P0 | Finish proof for new CLI/API/ACP/command paths. | CI covers auth, persistence, cancellation, parser framing bounds, and errors. Remaining API disconnect/shutdown and concurrent-client behavior needs explicit coverage and operator smoke tests. |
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

