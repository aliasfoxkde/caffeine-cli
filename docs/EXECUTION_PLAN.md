# Caffeine delivery plan

This plan tracks the work required to deliver the native Caffeine runtime end to end. Work proceeds in dependency order. A phase closes only when its artifacts exist, its acceptance checks pass, and the capability is usable through the documented interface. The Python implementation remains a test oracle; it is never a runtime handoff.

## Delivery target

One Rust runtime serves the native CLI, local API, MCP, ACP, and later GUI clients. It supports reliable agent turns, bounded and explicitly granted tools, durable isolated sessions, config-driven extensions, and optional Amortyx/OpenCodifier/llm.asm adapters. Linux is the first supported release target; Windows and macOS follow through the existing release matrix. Every supported behavior has an owning contract and an automated verification.

## Current verified baseline

- Native commands: `--version`, `help`, `status`, `provider`, `model`, `models`, `config`, stateless `ask`, persistent `chat`, `mcp`, and `pipe --check`.
- `chat` and bare `caffeine` start an interactive session; `caffeine chat <id>` resumes it. Messages are stored as bounded JSONL with atomic replacement and restrictive Unix permissions. Shell access requires the per-invocation `--tools` grant.
- MCP stdio supports 2026-07-28 stateless discovery/request envelopes and the 2025-11-25 initialize handshake, with bounded status/model/prompt tools and no shell access. CLI ask/chat cancellation is implemented and passes Harness Rust tests; MCP cancellation, local API, ACP, full Python command parity, and executable plugin system remain incomplete. Global JSON config inspection and personal-layer writes are implemented.
- `caffeine-amortyx` is a standalone model client for Fedora and T5500 on port 8082. It lists both live model catalogs, persists explicit backend/model selection, and sends bounded OpenAI-compatible requests without invoking the base `caffeine` binary. Fedora Turbo and T5500 Turbo each completed a live `OK` request after the T5500 GPU 1 service was restarted from its failed state.
- Phase 1 is merged in `db366ed`; phase 2 create/resume and chat management are merged in `7f6c739` and `863f741`. The `native-chat-locking` branch adds exclusive per-chat process locks; local Harness validation passed 35 library and 14 process/parity tests plus format, Clippy, and release build.
- The current `caffeine` symlink points to the Dec 18 `local-isolated-chat` binary, which reports ready but does not support current `provider`, `model`, or `config` commands. The installed binary is stale and must be replaced with a tested build from current source; do not overwrite the Python `a0lite` installation or its state.
- Existing checks and release facts are maintained in [QUALITY_PLAN.md](QUALITY_PLAN.md). Re-read CI and GitHub state before release actions.

## Phase 0 — Land the verified baseline

### Tasks

- [x] Confirm PR #18 still targets the intended base and its head matches the reviewed source.
- [x] Require green Rust, Python 3.12/3.13, CodeQL, dependency review, and workflow lint checks.
- [x] Merge the security/release baseline; preserve the current public release and installed Python command.
- [ ] Build the next release as a draft from the merged source; inspect Linux binary, DEB, Windows, macOS, checksums, notes, and provenance before publishing.
- [ ] Install a validated current-source binary under a new versioned path, then atomically move the `caffeine` symlink and retain the old binary for comparison; leave `a0lite` and its state untouched.

### Exit gate

The merged commit is identifiable; all required CI is green; release assets are downloadable and match checksums; Linux install/upgrade/uninstall is reversible; no release contains `caffeine-amortyx`.

## Phase 1 — Make a useful native agent turn

### Tasks

- [x] Implement the shared turn loop: provider request, streamed assistant response, ordered tool calls/results, follow-up requests, cumulative usage, and explicit termination limits.
- [x] Add native `terminal` tool schema and process execution with a fixed working directory, command-size cap, output cap, timeout, child termination, and exit status reporting.
- [x] Require an explicit CLI capability grant (`ask --tools`) before shell access; do not infer authorization from a model response or config loaded from an untrusted project.
- [x] Keep tool execution disabled by default. Emit bounded JSONL `tool_start` and `tool_result` events; keep diagnostics off protocol stdout.
- [x] Reject unknown tools, malformed arguments, excess calls, and round-limit exhaustion with explicit bounded errors returned to the model or caller.
- [x] Add loopback-provider process tests for a tool call followed by a final response, denied tool access, malformed calls, timeouts, output truncation, and exit failures.
- [x] Update CLI help, status JSON, security contract, and Rust module contracts to match observable behavior.

### Exit gate

An explicitly granted `caffeine ask --tools ...` can complete a provider → terminal → provider turn against a local fixture. Without the grant, no process starts. Tool event order, request bodies, limits, exit failures, and stdout purity are tested.

## Phase 2 — Persistent chats and dependable CLI operation

### Tasks

- [x] Create per-chat storage under `CAFFEINE_HOME` with atomic writes, restrictive Unix permissions, bounded JSONL records, and corruption checks.
- [x] Add interactive chat create/resume by stable ID with human and JSONL modes.
- [x] Add chat list, clear, and export commands with stable IDs and bounded outputs.
- [x] Persist system/user/assistant/tool messages without credentials, hidden reasoning, or environment values; provider/model/timestamp/usage metadata is pending.
- [x] Verify bare native startup, cross-process resume, persisted transcript, chat listing/export/clear, corrupted-history deletion, exclusive locking, permissions, formatting, tests, Clippy, and release build through backend-fixed Harness.
- [~] Add cancellation and shutdown handling; CLI Ctrl-C now cancels provider I/O and terminates active granted terminal process trees. Verify the slice; MCP cancellation and graceful shutdown remain open.
- [x] Prevent concurrent opens/clears of the same chat with an OS-level exclusive lock; separate chat IDs remain independent.
- [x] Persist bounded `--config` overrides as a private per-chat layer for new `--isolated` chats; resume merges that saved layer before process-local launch overrides.
- [~] Port command aliases and argument normalization from the Python registry; preserve output shape where AI automation depends on it. `?`, `new`, `exit`, and `quit` paths are implemented; the registry and remaining commands are open.
- [ ] Differential-test create, resume, clear, malformed history, permission failure, interrupted writes, and parallel chat behavior against the Python oracle.

### Exit gate

Chats survive restart, remain isolated, recover predictably from interruption/corruption, and pass state/output parity fixtures. The CLI can run repeated agent turns without losing history or silently switching sessions.

## Phase 3 — Complete the native command surface

### Tasks

- [~] Snapshot all 35 default Python command names, aliases, options, owners, and current Rust mappings in [COMMAND_PARITY.json](COMMAND_PARITY.json). Source-based side-effect/error notes are recorded for all 17 P0 commands; exact differential fixtures remain open for every command.
- [~] Port the registry and dispatcher before command implementations so unsupported and available commands are accurately discoverable. The Rust help alias `?` and `new` → `chat new` normalize before dispatch; the complete registry, aliases and argument contracts remain open.
- [x] Port core JSON config inspection and personal-layer `set`/`forget` with JSON Pointer, redaction, file locking, bounded atomic writes, and isolated process tests.
- [~] Port remaining core operational commands: direct provider/model selection is implemented with configured-provider validation and atomic related-setting writes; skills, files/context, terminal management, and diagnostics remain.
- [ ] Port remaining built-ins only when they serve agent operation or automation; document any intentionally dropped command with its replacement and safety rationale.
- [ ] Keep stdout/stderr/exit-code contracts stable for scripts; add `--json` or JSONL responses for structured operations.
- [ ] Gate each command on Python/Rust process comparisons over isolated state, including side effects and failure cases.

### Exit gate

Every command in the published native catalog is implemented or explicitly retired with a documented migration. No command is labeled supported from parsing alone.

## Phase 4 — Automation interfaces over the same runtime

### Tasks

- [ ] Define versioned request, event, error, capability, and cancellation types independent of transports.
- [~] Implement MCP stdio first, with bounded frames, clean stdout, tool discovery, per-request authorization, and structured errors. Current server supports modern discovery/requests and the legacy initialize/ping/tools/list/call flow, with status, models, and shell-disabled ask tools through the shared turn service; OS process access is the trust boundary, and cancellation is pending.
- [ ] Implement a loopback-only local API with explicit bind control, authentication token handling, request limits, and session ownership.
- [ ] Implement ACP over the same dispatcher with correct lifecycle, resume, cancellation, and capability negotiation.
- [ ] Ensure CLI, MCP, API, and ACP call the same runtime services; adapters may translate envelopes but may not duplicate agent logic.
- [ ] Test malformed/oversized frames, concurrent clients, disconnects, cancellation, auth denial, and cross-session isolation.

### Exit gate

CLI and MCP can execute the same fixture task and return equivalent typed outcomes. API/ACP are enabled only after their auth/session tests pass; remote access stays disabled until authenticated transport is verified.

## Phase 5 — Configurable extensions and safe legacy conversion

### Tasks

- [~] Finish config precedence, trust roots, `.env` parsing, variable expansion, per-chat overrides, write/forget behavior, atomicity, and permissions. Personal `.env` values now have bounded stdin-only set, redacted show/get, forget, locked atomic writes, and strict variable names. Exact Python setter byte parity and adversarial name/value/permission/symlink cases are covered. PR #37 CI passed Rust formatting, tests, Clippy, rustdoc, Python 3.12/3.13, and Windows path contracts; local Harness jobs remain queued behind the shared Cargo lease.
- [ ] Load enabled extensions once from trusted roots at startup; validate schema, version, source hash, and nearest-root precedence.
- [ ] Support declarative prompt, format, and routing rules without executing arbitrary code.
- [ ] Build a conversion inspector for Python plugins: inventory hooks/capabilities, identify supported declarative equivalents, and emit an explicit manual-review report for unsupported behavior.
- [ ] If scripting is required, run scripts in an isolated worker with denied-by-default capabilities, immutable approvals, CPU/memory/time/message limits, bounded IPC, crash recovery, and revocation.
- [ ] Test malicious manifests, path traversal, symlink escapes, hash changes, worker hangs/crashes, resource exhaustion, and denied capabilities.

### Exit gate

Extensions load deterministically from trusted roots. Conversion never silently grants capabilities. No third-party plugin code runs in-process, and unsafe/unrecognized features fail closed with actionable diagnostics.

## Phase 6 — Stack integrations and dynamic routing

### Tasks

- [ ] Implement provider selection and route policy as a typed decision with a recorded chosen route and rationale code.
- [ ] Integrate Amortyx via the provider contract with isolated credentials and explicit route errors.
- [x] Add the setup-specific `caffeine-amortyx` direct endpoint wrapper with live model discovery, explicit selection, separate state, and no base-CLI dependency.
- [ ] Integrate OpenCodifier for structured decisions only; validate schemas and preserve `verify`/`abstain` results.
- [ ] Evaluate `llm.asm` through the same provider interface and compare output quality, latency, memory, and reliability before enabling it.
- [ ] Prohibit silent provider switching. A failed selected route returns its provider, stage, stable code, retryability, and whether partial output was emitted.
- [ ] Add loopback and stack integration fixtures; include timeouts, bad schemas, rate limits, unavailable routes, and credential redaction.

### Exit gate

Route choice is inspectable and deterministic under fixture policy. Failures identify the chosen route and recovery options; no adapter hides errors or changes providers without policy approval.

## Phase 7 — Reliability, security, and operations

### Tasks

- [ ] Define invariants for tool execution, session ownership, config trust, secrets, event bounds, logs, and recovery in one threat model.
- [ ] Add structured bounded logs with rotation, redaction, correlation IDs, configurable retention, and no hidden reasoning by default.
- [ ] Test process crashes, disk full, corrupt config/history, interrupted writes, stalled providers, broken streams, terminal orphan cleanup, and graceful shutdown.
- [ ] Add fuzzing for CLI parsing, JSON config/manifests, provider SSE/tool-call deltas, MCP/ACP frames, and persisted messages.
- [ ] Run dependency audit, CodeQL, secret scanning, SBOM generation, release provenance, and review all actionable findings.
- [ ] Exercise least-privilege installation and update paths on clean Linux, macOS, and Windows machines; document uninstall and state backup/restore.
- [ ] Add authenticated remote operation only after local API hardening and session isolation are complete.

### Exit gate

Operational failures are observable, bounded, recoverable where safe, and covered by tests. Security controls are verified from the host, not inferred from workflow files.

## Phase 8 — Performance and task-quality proof

### Tasks

- [ ] Establish an identical task set for Python and Rust with fixed prompts, fixtures, providers, tool permissions, and success criteria.
- [ ] Separate startup, config load, dispatch, provider setup, first token, tool startup, complete task latency, and remote inference wait.
- [ ] Measure p50/p95 latency, peak RSS, CPU, file/network activity, binary size, dynamic linkage, dependency count, and task success.
- [ ] Use repeated randomized runs and report distributions, environment, sample count, and raw machine-readable results.
- [ ] Profile before optimizing. Apply SMD/hand-rolled optimizations only to measured hotspots, then rerun parity and quality gates.
- [ ] Require no task-quality regression and document which local paths meet the 10× target. Do not extrapolate a no-op health check to agent-task speed.

### Exit gate

Benchmark artifacts are reproducible and show the measured before/after resource tradeoffs. Performance claims are scoped to the paths and workloads that passed.

## Phase 9 — Supported releases and clients

### Tasks

- [ ] Ship signed/checksummed Linux binary and DEB first; install side-by-side with A0 Lite and verify clean update/rollback.
- [ ] Build and smoke-test Windows and macOS binary assets with checksums, SBOM, provenance, concise release notes, and the `v<semver>.<commit-hash>` tag convention.
- [ ] Publish only assets that passed target-specific smoke and CLI/API contract checks; omit `caffeine-amortyx` from all general releases.
- [ ] Add GUI only as a client of the shared runtime; avoid duplicating agent logic.
- [ ] Add browser/WASM, iOS, and Android as authenticated service clients with an explicit reduced capability matrix; do not imply local shell parity.
- [ ] Keep parallel installs and rollback paths; never overwrite the existing Python tool or its state during migration.

### Exit gate

Every advertised target has a tested capability matrix, reproducible artifact/checksum/provenance, install/update/uninstall guidance, and a verified rollback path.

## Cross-phase rules

- Keep changes vertical: one user-visible behavior, its contract, implementation, tests, and docs per slice.
- Use the shared Harness for Rust build/test/lint. If a required profile or infrastructure service is unavailable, record the exact blocked check and use PR CI for that check; never claim unrun validation passed.
- Use Python as an oracle only in isolated tests. Never start Python in the shipped Rust runtime as implicit failover.
- Do not broaden scope into benchmarks, GUI, mobile, or speculative optimizations before the runtime dependencies above them work.
- Update [QUALITY_PLAN.md](QUALITY_PLAN.md), the nearest `AGENTS.md`, and user docs as each phase changes the supported behavior.
- Keep the main branch releasable; each merged slice has green CI, clean diff, and an operator-facing failure contract.
