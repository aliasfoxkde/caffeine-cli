# Quality status and delivery gates

Audit date: 2026-12-29. Product: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current state

- The Python `a0lite/` tree remains the behavioral oracle and standalone executable. Caffeine does not launch Python as a fallback.
- PR #53 added API turn cancellation on client disconnect and merged as `dd217ff`; PR #57 added an end-to-end stalled-provider disconnect regression. PR #63 (`5fff354`) adds provider socket-close coverage. PR #64 (`59d21ad`) verifies API terminal-tool disconnect cleanup. PR #65 (`3fa412b`) adds clean API shutdown on SIGINT/SIGTERM; PR #66 (`b115c51`) verifies connection overflow and capacity recovery; PR #68 (`17862b5`) adds authenticated session-turn cancellation; PR #70 (`a55b710`) verifies session-history isolation; PR #71 (`59701f6`) verifies per-session cancellation-token scope and cleanup. Managed Harness tests (68 library and 37 integration tests), Clippy, formatting, and release build pass locally. Linux, Windows, Python, CodeQL, and dependency checks pass for the latest test PRs; the macOS target job remains queued. The v0.1.3 Linux binary is installed at `~/.local/share/caffeine-cli/releases/v0.1.3.a35aaf738cfb9019fbe7a71fcf3fd5828172282b-draft-verified/caffeine`; `~/.local/bin/caffeine` points to it. Earlier binaries remain available. Python `a0lite` and its state remain separate.
- Release `v0.1.0.11be3d634694b44e84ee61de2563932368031bd5` remains the latest published release. Tag `v0.1.3.a35aaf738cfb9019fbe7a71fcf3fd5828172282b` now has a staged draft with Linux x86_64 binary/DEB, Windows x86_64, macOS x86_64/arm64, and SHA-256 assets. All checksums pass; Linux runtime smoke checks pass; Windows and macOS formats were cross-built and inspected, with native smoke tests still open. Immutable releases must be re-enabled before publication. The older v0.1.2 draft remains available.
- The local Amortyx wrapper is separate from the official release and does not call the base CLI. Its loopback fixture passes. From SWARMONE, the configured Fedora address `192.168.0.202:8082` refuses connections, while alternate `192.168.1.202:8082` on that same Fedora host returns HTTP 200. A machine-local launcher explicitly sets that alternate Fedora address; the repository wrapper retains the requested default and supports explicit endpoint overrides. T5500 `192.168.0.203` has no neighbor entry from SWARMONE, ping has 100% loss, and port 8082 is unavailable; issue #61 tracks restoring reachability. Through the working Fedora address, the installed wrapper listed `Ultra`, `Turbo`, `Lite`, and `Pro`; it selected `Lite` in temporary state and returned `OK` from a real chat-completion request. Native `caffeine` was separately configured to the same direct Fedora provider, with the previous config backed up, and its `models --json` and `ask` commands also passed. An isolated live API run verified unauthenticated 401, authenticated status/model listing, and a real `/v1/turn` response; isolated MCP verified initialize, tool discovery, models, and ask with clean stdio. All four model catalog entries still report `served:false` and `loaded:false` despite successful inference. `status [--json]` now reports backend health separately from those catalog flags. The combined `models` view probes both independently and returns a partial JSON catalog with exit 2 and stable DNS, connection, timeout, HTTP or catalog error codes; explicit backend queries remain isolated. Its setup-specific endpoints and use are documented in `src/STACK_ADAPTERS.md`.
- PR #45 merged successfully. CI run `52213871190` passed Rust checks (format, tests, Clippy, optimized release build), Python 3.12/3.13, and Windows path contracts; CodeQL run `52213871191` passed all languages; dependency review `52213871261` passed. One transient Python 3.12 ACP test failed on its first run and passed on rerun and in the full local Python 3.12 suite. The merged source is verified by these checks; full behavioral parity is still open.
- PR #47 (`71f394ec5660f4a89825905d8085767718b4430d`) hardens HTTP request framing: only HTTP/1.0 and HTTP/1.1 are accepted; duplicate headers, transfer encoding, invalid lengths, oversized headers/bodies, and truncated bodies have parser coverage. PR CI passed. It postdates v0.1.2 and is included in v0.1.3. PR #53 adds API client-disconnect cancellation; PR #57 verifies session unlock after disconnect during a stalled provider turn. Harness format/tests/Clippy passed and PR CI passed after a transient Python 3.12 reference subprocess crash passed on rerun.
- The eight Dependabot PRs (#19–#23, #33, #43, #44) were reviewed and merged after all their CI and CodeQL checks passed; the Dependabot backlog is clear.
- The 35-row Python command inventory maps 22 commands to native code and documents 13 retirements. This mapping is not behavioral parity: exact success/error/side-effect fixtures remain open.
- Personal `.env` values support redacted show/get, bounded stdin-only set, and forget with locked private writes. Full Python config precedence and error parity remain open.
- Plugin discovery and Python conversion inspection are read-only. Native plugin execution and capability-bearing workers are not implemented. The native runtime does not yet provide Amortyx dynamic routing or OpenCodifier decision calls.
- The measured `pipe --check` dispatch benchmark ran 50 interleaved source/release pairs. Python p50/p95 were 171.674/192.150 ms with 28,876 KiB peak RSS; Rust was 3.348/4.024 ms with 9,364 KiB peak RSS. That is 51.3x median dispatch speed and 67.6% lower peak RSS on this no-model command only. It is not an agent-task speedup claim.
- A separate 31-run `help` startup benchmark of the staged v0.1.3 binary measured Python median/p95 155.765/167.047 ms and median sampled process-tree RSS 27,968 KiB; Rust measured 1.940/2.283 ms and 444 KiB. Both returned exit 0 with stable output per runtime, but stdout differs, so this is a startup/dispatch comparison and not an output-parity test. The 1 ms RSS sampler can miss brief peaks; it is not an agent-task speedup claim. See [the benchmark report](../tests/benchmarks/REPORT.md).
- Tag `v0.1.3.a35aaf738cfb9019fbe7a71fcf3fd5828172282b` was built by release workflow `52446826383`. Linux, Windows and both macOS target builds passed; the six-asset draft was staged and every checksum verified. The Linux binary passed version, pipe, status, MCP, ACP, authenticated API, and API disconnect smoke checks; a dropped session-turn request unlocked the session in 50 ms. Its DEB metadata and payload match the standalone binary. Windows/macOS native smoke, DEB install/removal, signing/notarization, SBOM and provenance remain open. No official v0.1.3 release is published yet; publication waits on immutable releases being re-enabled.

## Verification observed for the active branch

- Python oracle and wrapper contracts: `uv run python -m unittest discover -t . tests` — 103 tests passed after PR #58.
- Rust format, tests, Clippy, and optimized locked release build — passed in PR #45 CI run `52213474031`.
- Python 3.12/3.13 and Windows path contract — passed in CI run `52213474031`.
- CodeQL Rust, Python, and Actions — passed in run `52213474035`.
- The managed Harness format check for this branch passed. The full Rust test job remains queued because the backend-fixed resource gate reports I/O full pressure above its admission threshold; no direct Cargo build bypass was used.

Rust profiles must run through backend-fixed. If local resource admission blocks them, keep the check marked blocked and use PR CI; do not build around the Harness lease or report an unrun check as passing.

## Gaps in delivery order

| Priority | Work | Acceptance evidence |
|---|---|---|
| P0 | Finish v0.1.3 release verification and publication. | Linux smoke and all asset checksums passed; Windows/macOS native smoke and DEB install/removal remain. Publish the inspected draft after immutable releases are restored. |
| P0 | Finish proof for new CLI/API/ACP/command paths. | Merged CI covers auth, persistence, disconnect and explicit cancellation, parser framing bounds, errors, API session unlock, provider-socket teardown, terminal process-tree termination, API signal shutdown, and connection-limit recovery. Sequential API session-history and cancellation-token isolation tests pass locally and in hosted Rust checks; simultaneous turn isolation remains open. |
| P1 | Close parity for each of the 35 Python command rows. | Every retained command has differential tests for args, stdout/stderr, exit code, errors and state; each retirement has a tested replacement or documented AI/safety rationale. |
| P1 | Complete config and persistence parity. | Differential fixtures cover precedence, malformed files, environment, symlinks, locking, permissions, interrupted writes, and recovered chat state. |
| P1 | Harden API/ACP operations. | API request-scoped turn cancellation is linked to client disconnect and has an authenticated session cancel route; stalled-provider, disconnect, and explicit-cancel fixtures verify session unlock, and tool fixtures verify process-tree termination. Signal shutdown, connection-limit recovery, sequential session-history isolation, and token scoping are tested. Stateless API cancellation, simultaneous turn isolation, ACP stdio purity, and operator smoke tests still need coverage. |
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

