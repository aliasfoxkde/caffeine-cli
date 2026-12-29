# Caffeine delivery plan

This plan tracks the work required to deliver the native Caffeine runtime end to end. Work proceeds in dependency order. A phase closes only when its artifacts exist, its acceptance checks pass, and the capability is usable through the documented interface. The Python implementation remains a test oracle; it is never a runtime handoff.

## Delivery target

One Rust runtime serves the native CLI, local API, MCP, ACP, and later GUI clients. It supports reliable agent turns, bounded and explicitly granted tools, durable isolated sessions, config-driven extensions, and optional Amortyx/OpenCodifier/llm.asm adapters. Linux is the first supported release target; Windows and macOS follow through the existing release matrix. Every supported behavior has an owning contract and an automated verification.

## Current verified baseline

- Native commands: `--version`, `help`, `status`, `models`, `config show|get|set|forget`, `context`, `compact`, `trust`, `init`, `cleanup`, `info`, `plugins`, `tips`, `sessions`, `provider`, `model`, `params`, `reasoning`, `cwd`, stateless `ask`, persistent `chat`, `pipe --check`, loopback `serve`, and stdio `acp`.
- `chat` and bare `caffeine` start an interactive session; `caffeine chat <id>` resumes it. Messages are stored as bounded JSONL with atomic replacement and restrictive Unix permissions. Shell access requires the per-invocation `--tools` grant.
- MCP stdio supports 2026-07-28 stateless discovery/request envelopes and the 2025-11-25 initialize handshake, with bounded status/model/prompt tools and no shell access. `notifications/cancelled` stops in-flight ask/model calls and suppresses their response. The authenticated loopback local API and ACP stdio transport are implemented. All 35 Python command names are mapped to native implementations or documented retirements in [COMMAND_PARITY.json](COMMAND_PARITY.json); external session routing and executable plugins remain retired/disabled. Global JSON config inspection, personal-layer writes, and bounded redacted personal `.env` management through stdin are implemented. Local CLI cancellation, consistent failed-turn history, chat metadata, provider/model/params/reasoning/cwd/title/context/compact/goal controls, ops commands, and executable-relative resource lookup are implemented.
- The command/API/ACP work merged through PR #45 as `5e65557e30aa6657fb46a0833d9ed4fde8ce2b49`. Rust checks, Python 3.12/3.13, Windows path contracts, CodeQL, and dependency review passed. One transient Python 3.12 ACP test failed once, then passed on rerun and in the complete local suite. These checks verify the merged commit's CI gates, not full Python behavioral parity or production readiness.
- Phase 1 is merged in `db366ed`; phase 2 create/resume and chat management are merged in `7f6c739` and `863f741`. The `native-chat-locking` branch adds exclusive per-chat process locks; local Harness validation passed 35 library and 14 process/parity tests plus format, Clippy, and release build.
- The staged v0.1.3 Linux release binary passed version, pipe, status, MCP, ACP and authenticated API status smoke checks. It is installed at `~/.local/share/caffeine-cli/releases/v0.1.3.a35aaf738cfb9019fbe7a71fcf3fd5828172282b-draft-verified/caffeine`; `~/.local/bin/caffeine` points to it. `caffeine-v0.1.2`, `caffeine-v0.1.2-previous`, and `caffeine-v0.1.1` preserve prior builds. Python `a0lite` and its state remain separate.
- Tag `v0.1.3.a35aaf738cfb9019fbe7a71fcf3fd5828172282b` was built by exact-tag workflow run `52446826383`. Linux, Windows and both macOS target builds passed; the six-asset draft was staged and every checksum verified. The Linux binary passed API client-disconnect smoke: a dropped streamed session request released its lock in 50 ms. The DEB payload matches the standalone binary. Windows/macOS native smoke, DEB install/removal, SBOM, provenance, signing/notarization and publication remain open. Publication waits on immutable releases being restored. See [QUALITY_PLAN.md](QUALITY_PLAN.md) for measured facts and remaining gates.

## Phase 0 — Land the verified baseline

### Tasks

- [x] Confirm PR #18 still targets the intended base and its head matches the reviewed source.
- [x] Require green Rust, Python 3.12/3.13, CodeQL, dependency review, and workflow lint checks.
- [x] Merge the security/release baseline; preserve the current public release and installed Python command.
- [x] Build and verify the v0.1.2 draft's Linux binary, DEB, Windows and macOS cross-build formats, and checksums; leave it unpublished until immutable-release settings and remaining release gates are complete.
- [x] Verify installed `caffeine` uses the staged v0.1.2 binary and the previous Rust builds remain available under separate aliases; leave `a0lite` and its state untouched.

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
- [x] Persist system/user/assistant/tool messages without credentials, hidden reasoning, or environment values. Chat metadata preserves unknown fields and records provider, model, created/updated timestamps, turns, cumulative usage, and title.
- [x] Verify bare native startup, cross-process resume, persisted transcript, chat listing/export/clear, corrupted-history deletion, exclusive locking, permissions, formatting, tests, Clippy, and release build through backend-fixed Harness.
- [~] Add cancellation and shutdown handling; persist a consistent incomplete-turn state and report whether a tool may still be running. Local SIGINT/SIGTERM provider and terminal cancellation, MCP `notifications/cancelled`, ACP `session/cancel`, API session and stateless-turn cancellation, graceful API shutdown, consistent tool-result pairing, and exit code 130 are implemented; in-flight worker reporting remains open.
- [x] Prevent concurrent opens/clears of the same chat with an OS-level exclusive lock; separate chat IDs remain independent.
- [x] Persist bounded `--config` overrides as a private per-chat layer for new `--isolated` chats; resume merges that saved layer before process-local launch overrides.
- [~] Port command aliases and argument normalization from the Python registry; preserve output shape where AI automation depends on it. `?`, `new`, and `thinking`/`effort` normalize before dispatch; interactive `/exit`, `/quit`, `/help`, `/continue`, `/params`, `/reasoning`, `/model`, `/provider`, `/title`, and `/cwd` are implemented; the full registry remains open.
- [ ] Differential-test create, resume, clear, malformed history, permission failure, interrupted writes, and parallel chat behavior against the Python oracle.

### Exit gate

Chats survive restart, remain isolated, recover predictably from interruption/corruption, and pass state/output parity fixtures. The CLI can run repeated agent turns without losing history or silently switching sessions.

## Phase 3 — Complete the native command surface

### Tasks

- [~] Snapshot all 35 default Python command names, aliases, options, owners, and current Rust mappings in [COMMAND_PARITY.json](COMMAND_PARITY.json). The native catalog exposes 24 commands plus subcommands; 22 parity rows are implemented and 13 are explicitly retired with replacements or safety rationale. Exact Python/Rust differential fixtures remain open for every command.
- [~] Port the registry and dispatcher before command implementations so unsupported and available commands are accurately discoverable. Aliases `?`, `new`, `resume`, `thinking`, and `effort` normalize before dispatch; help lists the native catalog. Interactive goal rounds are implemented; full Python registry metadata and exact argument contracts remain open.
- [x] Port core JSON config inspection and personal-layer `set`/`forget` with JSON Pointer, redaction, file locking, bounded atomic writes, and isolated process tests.
- [~] Port remaining core operational commands: direct provider/model selection, effective `params` and `reasoning`, `cwd`, chat title, `trust`, `init`, `info`, `cleanup`, `plugins` discovery/conversion inspection, `tips`, `sessions`, `context`, `compact`, interactive goal rounds, and interactive chat commands are implemented. Persistent terminal management, pause/message steering, and remaining UI-only diagnostics are retired as recorded in [COMMAND_PARITY.json](COMMAND_PARITY.json).
- [x] Port remaining built-ins only when they serve agent operation or automation; document any intentionally dropped command with its replacement and safety rationale. UI-only, steering, persistent-shell, update, image, and transcript commands are recorded as retired with replacements; goal rounds run in interactive chat.
- [ ] Keep stdout/stderr/exit-code contracts stable for scripts; add `--json` or JSONL responses for structured operations.
- [ ] Gate each command on Python/Rust process comparisons over isolated state, including side effects and failure cases.

### Exit gate

Every command in the published native catalog is implemented or explicitly retired with a documented migration. No command is labeled supported from parsing alone.

## Phase 4 — Automation interfaces over the same runtime

### Tasks

- [~] Define versioned request, event, error, capability, and cancellation types independent of transports. `runtime.rs` owns shared snapshot preparation, typed runtime errors, cancellation tokens, and the turn entry point used by API and ACP; CLI and MCP still call `agent::run_turn` through their own adapters.
- [~] Implement MCP stdio first, with bounded frames, clean stdout, tool discovery, per-request authorization, and structured errors. Current server supports modern discovery/requests and the legacy initialize/ping/tools/list/call flow, with status, models, and shell-disabled ask tools through the shared turn service; OS process access is the trust boundary. `notifications/cancelled` cancels in-flight ask/model requests without a response; broader concurrent-session and failure-boundary coverage remains open.
- [x] Implement a loopback-only local API with explicit bind control, authentication token handling, request limits, and session ownership. `caffeine serve [--port <port>] [--allow-tools]` binds `127.0.0.1`, requires a bearer token, limits requests to 1 MiB, reuses stored chats with their process locks, and supports authenticated session cancellation at `POST /v1/sessions/{id}/cancel` and stateless cancellation at `POST /v1/turns/{request_id}/cancel`.
- [x] Implement ACP over the same dispatcher with correct lifecycle, resume, cancellation, and capability negotiation. `caffeine acp` handles initialize, new/resume, prompt, cancel, and model config selection over bounded JSON-RPC lines.
- [~] Ensure CLI, MCP, API, and ACP call the same runtime services; adapters may translate envelopes but may not duplicate agent logic. All four call the shared turn loop and cancellation token; API and ACP use `runtime.rs` for snapshot preparation, while CLI and MCP still keep local setup wrappers.
- [~] Test malformed/oversized frames, concurrent clients, disconnects, cancellation, auth denial, and cross-session isolation. API parser tests reject unsupported versions, duplicate headers, transfer encoding, invalid lengths, oversized headers/bodies, and truncated bodies (PR #47, CI passed). API auth denial/session lifecycle and ACP initialize/new/resume/prompt/config flows have loopback tests; ACP stdout is drained after shutdown and every remaining line is checked as JSON-RPC. PR #57 disconnects during a stalled provider turn and verifies session unlock; PR #64 verifies provider-socket teardown and terminal process-tree termination; PR #65 verifies API SIGINT/SIGTERM shutdown; PR #66 verifies connection overflow and recovery; PR #68 verifies authenticated API cancellation of a tool process tree and rejects cancellation when the session is idle; PR #70 verifies provider-request and stored-history isolation; PR #71 verifies session cancellation-token scoping and cleanup. Identified stateless turns support `POST /v1/turns/{id}/cancel`; disconnect, duplicate-ID, idle-ID, and request-ID scope tests are included. A live duplicate active session request returns HTTP 409 `session_busy`. Cancellation of concurrent session B is verified not to close session A's stalled provider socket; successful simultaneous turns across sessions remain open.

### Exit gate

CLI and MCP can execute the same fixture task and return equivalent typed outcomes. API/ACP are enabled only after their auth/session tests pass; remote access stays disabled until authenticated transport is verified.

## Phase 5 — Configurable extensions and safe legacy conversion

### Tasks

- [x] Finish config precedence, trust roots, `.env` parsing, variable expansion, per-chat overrides, write/forget behavior, atomicity, and permissions.
- [~] Load enabled extensions once from trusted roots at startup; validate schema, version, source hash, and nearest-root precedence. Manifest validation and nearest-root discovery are implemented and used by info/plugins; source hashes and startup extension loading remain open while execution stays disabled.
- [~] Support declarative prompt, format, and routing rules without executing arbitrary code. Manifest commands/formatting/config schema are parsed and validated; applying declarative rules remains open.
- [x] Build a conversion inspector for Python plugins: inventory hooks/capabilities, identify supported declarative equivalents, and emit an explicit manual-review report for unsupported behavior. `caffeine plugins inspect <path> [--json]` emits the bounded report.
- [~] If scripting is required, run scripts in an isolated worker with denied-by-default capabilities, immutable approvals, CPU/memory/time/message limits, bounded IPC, crash recovery, and revocation. No scripting worker is enabled: Python plugin files are reported for manual review and execution stays denied by default.
- [~] Test malicious manifests, path traversal, symlink escapes, hash changes, worker hangs/crashes, resource exhaustion, and denied capabilities. Manifest/symlink/size rejection and conversion-report tests exist; worker and hash-change tests remain inapplicable until a worker exists.

### Exit gate

Extensions load deterministically from trusted roots. Conversion never silently grants capabilities. No third-party plugin code runs in-process, and unsafe/unrecognized features fail closed with actionable diagnostics.

## Phase 6 — Stack integrations and dynamic routing

### Tasks

- [ ] Implement provider selection and route policy as a typed decision with a recorded chosen route and rationale code.
- [ ] Integrate Amortyx via the provider contract with isolated credentials and explicit route errors.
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

- [~] Ship checksummed Linux binary and DEB; install side-by-side with A0 Lite. Draft checksums and Linux runtime smoke passed. The DEB payload was extracted and executed, and rootless `dpkg --root` install/removal passed in a temporary root using the host dependency inventory; elevated clean-host install and upgrade/rollback remain.
- [~] Build and smoke-test Windows and macOS binary assets with checksums, SBOM, provenance, concise release notes, and the `v<semver>.<commit-hash>` tag convention. Cross-builds and executable-format checks passed for Windows and both macOS architectures. Target-native smoke tests, SBOM, provenance, signing/notarization and clean-host checks remain open.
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
