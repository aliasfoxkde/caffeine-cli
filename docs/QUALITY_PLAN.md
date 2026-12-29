# Quality status and delivery gates

Audit date: 2026-12-28. Product: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current state

- The Python `a0lite/` tree remains the behavioral oracle and standalone executable. Caffeine does not launch Python as a fallback.
- PR #45 is merged to `main` as `5e65557e30aa6657fb46a0833d9ed4fde8ce2b49`. The v0.1.2 Linux binary from the staged release draft is installed at `~/.local/share/caffeine-cli/releases/v0.1.2.5e65557e30aa6657fb46a0833d9ed4fde8ce2b49-draft-verified/caffeine`; `~/.local/bin/caffeine` points to it. `caffeine-v0.1.2-previous` preserves the prior build and `caffeine-v0.1.1` remains available. Python `a0lite` and its state remain separate.
- Release `v0.1.0.11be3d634694b44e84ee61de2563932368031bd5` remains the latest published release. The superseded v0.1.1 draft was removed. The v0.1.2 tag `v0.1.2.5e65557e30aa6657fb46a0833d9ed4fde8ce2b49` now has a staged draft with Linux x86_64 binary/DEB, Windows x86_64, macOS x86_64/arm64, and SHA-256 assets. All asset checksums pass; Linux runtime smoke checks pass; Windows and macOS formats were cross-built and inspected, with native smoke tests still open. Immutable releases must be re-enabled before publication.
- The local Amortyx wrapper is separate from the official release and does not call the base CLI. Its loopback fixture passes; live checks from this host found Fedora `192.168.0.202:8082` refusing connections and T5500 `192.168.0.203:8082` timing out. Its setup-specific endpoints and use are documented in `src/STACK_ADAPTERS.md`.
- PR #45 merged successfully. CI run `52213871190` passed Rust checks (format, tests, Clippy, optimized release build), Python 3.12/3.13, and Windows path contracts; CodeQL run `52213871191` passed all languages; dependency review `52213871261` passed. One transient Python 3.12 ACP test failed on its first run and passed on rerun and in the full local Python 3.12 suite. The merged source is verified by these checks; full behavioral parity is still open.
- PR #47 (`71f394ec5660f4a89825905d8085767718b4430d`) hardens HTTP request framing: only HTTP/1.0 and HTTP/1.1 are accepted; duplicate headers, transfer encoding, invalid lengths, oversized headers/bodies, and truncated bodies have parser coverage. PR CI passed. This postdates the v0.1.2 tag, so it is not in that release artifact. The local Harness test job could not be admitted because shared-host I/O pressure blocked heavy jobs; it was canceled before start. PR CI is the verification for this change.
- The eight Dependabot PRs (#19–#23, #33, #43, #44) were reviewed and merged after all their CI and CodeQL checks passed; the Dependabot backlog is clear.
- The 35-row Python command inventory maps 22 commands to native code and documents 13 retirements. This mapping is not behavioral parity: exact success/error/side-effect fixtures remain open.
- Personal `.env` values support redacted show/get, bounded stdin-only set, and forget with locked private writes. Full Python config precedence and error parity remain open.
- Plugin discovery and Python conversion inspection are read-only. Native plugin execution and capability-bearing workers are not implemented. The native runtime does not yet provide Amortyx dynamic routing or OpenCodifier decision calls.
- The measured `pipe --check` dispatch benchmark ran 50 interleaved source/release pairs. Python p50/p95 were 171.674/192.150 ms with 28,876 KiB peak RSS; Rust was 3.348/4.024 ms with 9,364 KiB peak RSS. That is 51.3x median dispatch speed and 67.6% lower peak RSS on this no-model command only. It is not an agent-task speedup claim.
- A separate 31-run `help` startup benchmark of the staged v0.1.2 binary measured Python median/p95 167.630/193.901 ms and median sampled process-tree RSS 27,904 KiB; Rust measured 1.710/2.423 ms and 464 KiB. Both returned exit 0 with stable output per runtime, but stdout differs, so this is a startup/dispatch comparison and not an output-parity test. The 1 ms RSS sampler can miss brief peaks; it is not an agent-task speedup claim. See [the benchmark report](../tests/benchmarks/REPORT.md).
- Tag `v0.1.2.5e65557e30aa6657fb46a0833d9ed4fde8ce2b49` is pushed. Release workflow `52440165702` passed Linux, Windows and macOS builds and staged the v0.1.2 draft. All six assets were downloaded and checksum-verified. The Linux binary passed version, pipe, status, MCP, ACP and authenticated API smoke checks; its DEB metadata and payload match the standalone binary. Windows and macOS assets have the expected executable formats, but target-native smoke tests, DEB install/removal, signing/notarization, SBOM and provenance remain open. No official v0.1.2 release is published yet; publication waits on immutable releases being re-enabled.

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
| P0 | Finish v0.1.2 release verification and publication. | Linux smoke and all asset checksums passed; Windows/macOS native smoke and DEB install/removal remain. Publish the inspected draft after immutable releases are restored. |
| P0 | Finish proof for new CLI/API/ACP/command paths. | CI covers auth, persistence, cancellation, parser framing bounds, errors, and API socket-disconnect detection. End-to-end API cancellation during provider/tool work, shutdown, and concurrent-client behavior still need explicit coverage and operator smoke tests. |
| P1 | Close parity for each of the 35 Python command rows. | Every retained command has differential tests for args, stdout/stderr, exit code, errors and state; each retirement has a tested replacement or documented AI/safety rationale. |
| P1 | Complete config and persistence parity. | Differential fixtures cover precedence, malformed files, environment, symlinks, locking, permissions, interrupted writes, and recovered chat state. |
| P1 | Harden API/ACP operations. | API request-scoped turn cancellation is linked to client disconnect and covered by loopback watcher tests. API concurrency, session isolation, cancellation during real provider/tool work, stdio purity, and shutdown still need explicit coverage and operator smoke tests. |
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

