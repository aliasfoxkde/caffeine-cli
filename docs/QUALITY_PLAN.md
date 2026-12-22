# Quality audit and delivery plan

Audit baseline: 2026-12-18. Project: Caffeine-cli. Repository: `aliasfoxkde/caffeine-cli`.

## Current assessment

- Python remains the behavioral reference and independent executable. Native Rust supports `--version`, bounded help/status, `provider`/`model` selection, `models`, redacted JSON config and personal `.env` management, stateless streamed `ask`, persistent interactive `chat`, chat list/resume/clear/export, and `pipe --check`. Chat messages use bounded atomic JSONL storage under `CAFFEINE_HOME`, with an exclusive per-chat process lock; shell access is denied unless `--tools` is explicitly supplied. CLI ask/chat cancellation is implemented and passes Harness tests on PR #38. Full Python command/config parity, MCP cancellation, local API/ACP transports, and plugin execution remain incomplete; MCP stdio is implemented for status, models, and prompt-only ask. Unsupported commands never hand off to Python. The published release predates this behavior and still contains the older handoff until a new draft is built.
- Installed executable check (2026-12-20): `~/.local/bin/caffeine` points to `local-isolated-chat-20261218`, which predates native `provider`, `model`, and `config` dispatch. `caffeine status --json` reports ready, but `caffeine provider`, `caffeine model`, and `caffeine config show` return `unsupported_command`. This install is not a valid smoke target for current source; promote a separately built and tested current-source binary before switching the symlink.
- `bin/caffeine-amortyx` now runs independently of `caffeine`, queries the live Fedora/T5500 catalogs on port 8082, persists explicit model selection in a private file, and sends direct chat-completion requests. Live `/v1/models` and `Turbo` completion checks passed on both endpoints on 2026-12-21 after restarting the T5500 GPU 1 model service. Local `amortyx models` still gets 401 from the separately configured localhost:8787 Amortyx router when `AMORTYX_API_KEY` is absent; this wrapper intentionally uses the requested 8082 endpoints instead.
- Rust currently has read-only plugin manifest parsing and trusted-root discovery. This is not plugin execution: no worker starts, no capability is granted, and the discovery module is not yet wired into main startup.
- The Rust library resolves trusted roots, loads layered JSON and `.env` snapshots, applies launch overrides, and overlays inherited process environment for provider commands. `config show|get` reads the merged settings snapshot with key-name secret redaction; `set|forget` write only the selected personal layer with bounded locked atomic persistence. `config env` manages bounded, redacted personal `.env` values through stdin. New `--isolated` chats persist a bounded private JSON override layer and resume it before process-local overrides. Full Python precedence, write, and error parity remains open. `CAFFEINE_HOME` owns native state; `A0LITE_HOME` is ignored by Caffeine.
- The provider client and native `models [--json]` command are merged on `main`. The native `ask` path is stateless. `chat` reuses the turn loop with a persistent message vector, resumes by stable ID, and emits session lifecycle events in JSONL mode. Chat list/clear/export, corruption recovery, exclusive per-chat process locks, and persisted isolated overrides are implemented. CLI cancellation is implemented and passes the managed Rust test profile on PR #38; MCP cancellation and remaining phase 2 durability requirements remain open.
- Native command alias normalization now maps `?` to `help` and `new` to `chat new` before dispatch. Interactive chats accept `exit`/`quit` and `/exit`/`/quit`. `help` lists aliases in human and JSON output. This is a focused compatibility slice; it does not close the Python command registry or parity inventory.
- Native `provider [name]` and `model [id]` now show or persist selections. Provider changes validate configured provider settings, preserve the selected key reference, clear a model from the previous provider, and write related fields under one config lock/atomic replacement. Typed model IDs are accepted; interactive provider/model dialogs and chat notes remain incomplete.
- `config env` manages only the trusted personal `.env`: bounded stdin-only writes, redacted show/get, and forget preserve unrelated lines and use private atomic replacement. Values never appear in command arguments or output. Tests cover exact persisted bytes against the Python setter, redaction, duplicate removal, invalid names/values, private permissions, and symlink refusal. PR #37 CI passed Rust formatting, tests, Clippy, rustdoc, Python 3.12/3.13, and Windows path contracts at `ea1972d`; local Harness jobs remain queued behind the shared Cargo lease.
- The locked `reqwest` client adds 89 unique packages to the normal dependency tree. The current official binary is 3,053,808 bytes; the previous pre-provider release binary was 484,536 bytes. The current Linux binary dynamically needs glibc and libgcc. Re-measure runtime memory and cross-build sizes before promoting it.
- The required product shape is one transport-independent runtime behind CLI, local API, MCP, ACP and a GUI. AI/automation responses should be typed, compact and bounded; logs and indexed knowledge support recovery without forcing transcript dumps.
- The Cargo package is `caffeine-cli` version `0.1.0`; its executable is `caffeine`. The retained Python package remains `a0lite` for behavioral tests only. An official Linux release is published; agent runtime parity remains incomplete.
- Current official Linux x86_64 release [`v0.1.0.11be3d634694b44e84ee61de2563932368031bd5`](https://github.com/aliasfoxkde/caffeine-cli/releases/tag/v0.1.0.11be3d634694b44e84ee61de2563932368031bd5) publishes the `caffeine` binary and checksums. Its release also has a legacy `caffeine-amortyx` asset; GitHub marks the release immutable, so that individual asset cannot be removed without deleting the entire release and permanently retiring its tag. The updated release workflow will not include the wrapper again. The local wrapper and previous installs remain available.
- The local `upstream` Git remote is removed and the GitHub repository is renamed and detached from the fork network (verified 2026-12-17: `isFork=false`, `parent=null`). Continue periodic read-only audits of the original A0 Lite source; do not reconnect or merge it wholesale.
- Latest original A0 Lite history was audited through v0.14.0. Applicable Rust work is tracked in [issue #1](https://github.com/aliasfoxkde/caffeine-cli/issues/1) (terminal argument normalization) and [issue #2](https://github.com/aliasfoxkde/caffeine-cli/issues/2) (portable backend traits). The optional community plugin index is deferred. See `docs/UPSTREAM_AUDIT.md`.
- Release target classes are explicit: Linux/macOS/Windows can provide the full local CLI/service after native process parity; iOS/Android and browser/WASM are authenticated clients of that service, with local capability differences documented. No mobile or browser target has been built yet.
- Cargo retains three-part SemVer. Release tags use `v<major>.<minor>.<patch>.<full-commit-hash>`. The tagged release workflow builds Linux x86_64 binary and `.deb`, Windows x86_64, macOS Intel and Apple Silicon assets with SHA-256 checksums, then stages a draft. Once all target jobs succeed, review the assets, enable immutable releases and publish the draft. An official release does not imply feature parity.
- The isolated Python registry has 35 default core/bundled command names, including aliases and option descriptions. [`COMMAND_PARITY.json`](COMMAND_PARITY.json) tracks native mappings; exact side-effect/error contracts and most command implementations remain open.
- The Rust smoke benchmark is limited to `pipe --check`: 11 interleaved runs of the current release matched Python stdout, stderr, and exit status. Median time was 159.286 ms in Python and 2.062 ms in Rust; sampled RSS medians were 29,616 KiB and 364 KiB at a 5 ms interval. These are process-start numbers for a no-model health command, not end-to-end agent evidence; the short-lived Rust process may exit between samples.
- The external CLI campaign is a separate historical baseline from A0 Lite. Caffeine-cli has not run a parity-level task campaign, so none of those results imply a Caffeine-cli speedup.
- Existing Python contract tests and Rust tests are present. Pull request CI runs both suites. The inherited A0 Lite/PyPI release workflow, funding file and unused branding assets were removed. The release workflow now builds the planned platform matrix from source-verified tags; successful target builds are still pending.
- Repository security controls verified 2026-12-18: private vulnerability reporting, Dependabot security updates, secret scanning, push protection, and the `Safeguards` ruleset are enabled. The repository-level immutable-release setting is disabled while the next draft is prepared; already-published releases remain immutable, including their legacy `caffeine-amortyx` asset. Historical release notes now warn that the wrapper is unsupported and setup-specific; the workflow omits it in future assets. `SECURITY.md`, the current security model, CodeQL v4 scanning for Rust/Python/Actions, and Dependabot version-update schedules are in the worktree; CodeQL's first successful scan is pending. Secret scanning for non-provider patterns remains disabled because the repository API did not apply the requested change; verify eligibility and enable it if GitHub permits. Coverage uploads and code-quality rules still need separate setup.
- Initial root guidance used generic Cargo profile names that do not exist in the Harness manager. Current instructions now use the repository profiles `a0lite-rust-fmt`, `a0lite-rust-tests`, and `a0lite-rust-clippy`, plus `cargo-build-release`. GitForge’s local check reached a host admission block for Cargo commands, and its hosted pipeline listing returned 401. Aegis direct scan also requires managed admission. These are infrastructure gaps, not successful validations.
- Rust parity tests cover launch argument handling, native chat startup without fallback, cross-process resume and management operations over isolated state, capability status, pipe health, config-root precedence, bounded JSON help, personal config read/write and secret redaction, native provider model discovery, one-shot/tool turns, and MCP stdio initialize/list/status calls. Rust unit tests verify exclusive session locks, atomic private writes, and safe deletion of corrupt history. Native Rust still lacks cancellation, plugin execution, local API, and ACP; MCP ask/model calls still need loopback-provider and failure-boundary coverage.
- Rust also has a compact Caffeine-only `help --json` catalog for supported commands and parsed-only launch flags. It does not yet match Python's dynamic command inventory; [issue #6](https://github.com/aliasfoxkde/caffeine-cli/issues/6) tracks the full registry and dispatch port.
- MCP stdio supports 2026-07-28 stateless discovery/request envelopes and 2025-11-25 initialization, with status, model discovery, and prompt-only ask through the shared turn service. It bounds JSON-RPC frames and ask output; provider timeout applies and request cancellation remains pending. Terminal execution is not exposed. The authenticated local API, ACP, GUI frontend, and full shared typed request/event core remain incomplete. Mobile and browser use authenticated service access. Accessibility criteria will be scoped and tested per actual frontend before release claims.
- A Python terminal startup race was reproduced and fixed: a startup timeout could mark a shell ready and lose the first command. Startup now has a separate 10 second deadline, reports when a command was not run, and leaves the shell available for startup retry.
- Python verification passed all 100 tests on Python 3.12 and 3.13; a full coverage run also passed all 100 tests on Python 3.13. Scoped coverage (`a0lite/*`) is 80.95% line (3,931/4,681) and 70.93% branch (1,003/1,414); generated temporary extension sources required `--ignore-errors` during report generation and were excluded from the scoped report.
- CI was added for Python 3.12/3.13 and Rust stable format, test, Clippy, and rustdoc checks. `actionlint` passes. The pinned checkout and setup-uv SHAs were resolved from their upstream v6 tags on 2026-12-17. Release workflow action references are pinned and write permission is scoped to the release job.
- README and Rust plugin/adapter documents now label inherited Python marketing and proposed Rust contracts so current capabilities are not overstated.
- Historical bridge work: the no-argument failure reproduced in Harness job `91871b63-0a2b-4809-9e82-465eb8735e4b`, and a temporary Python handoff was added. That handoff is now being removed because it concealed missing native behavior and made the executable environment-dependent. The current contract is explicit failure plus a capability report.
- Historical Amortyx bridge work: a Python compatibility request required selecting the credential-aware `a0lite-amortyx` launcher. That path is no longer used by Caffeine. The local `caffeine-amortyx` wrapper now selects a native provider/model and isolated native state; credentials must use the standard native provider configuration.
- No prior Claude session transcript for this checkout was found in the local transcript search; Git history and current docs were used as the handoff baseline.
- An earlier Linux binary remains published and installed beside `a0lite`; it predates the explicit-error source change and still contains the old handoff. The staged next release must replace it only after all assets and behavior are verified.

## Production-readiness gaps and order

| Priority | Gap | Required result before advancing |
|---|---|---|
| P0 — explicit capability and error reporting | Interactive turns and most commands are still incomplete | Bare startup and unsupported commands fail with stable codes; `status --json` lists what is and is not implemented. No runtime handoff masks the gap. |
| P1 | Native model discovery exists; no native agent loop | Close config snapshot parity and consume the provider client in one native agent turn with streamed events and bounded history. Then add cancellation and tool execution behind explicit capabilities. Validate request bytes, event order, errors and transcript against loopback fixtures before paired Amortyx requests. |
| P2 | Rust commands, settings and persistence are partial | Port the dynamic command registry, exact errors/aliases, config save/forget, per-process snapshots, chat history, resume/clear and atomic writes. Differential-test observable outputs and disk state. |
| P3 | Automation transport coverage is partial | MCP stdio supports status/models/ask with bounded frames and no shell grant; add cancellation and protocol adversity coverage, then implement authenticated local API and ACP over a shared typed request/event core. |
| P4 | Plugin discovery is read-only | Add declarative config/format rules and safe conversion tooling. Add script hooks only with deterministic limits; place capability-bearing plugins in an OS-isolated worker, with approvals bound to immutable source hashes and capabilities denied by default. |
| P5 | Stack integrations are design-only | Exercise Amortyx end-to-end; add OpenCodifier structured routing with validation and explicit abstention; integrate `llm.asm` only behind the provider interface with typed failure reporting and no implicit route substitution. |
| P6 | Production hardening is incomplete | Add security review, crash/recovery and load tests, structured redacted logs, observability, coverage baseline, task-quality/performance comparison, SBOM/provenance and supported-platform builds. Keep mobile/WASM as service clients with reduced capabilities. |

Production readiness requires P0–P6 acceptance evidence, not just a successful build or release. The Python reference remains available as a separate executable and test oracle; the native CLI does not fall back to it.

## Transparent task list

Status: `[x]` complete, `[~]` active, `[ ]` pending, `[!]` blocked, `[-]` not applicable.

### Phase 0 — Baseline and reproducibility

- [x] Confirm branch, clean starting tree, remote, and latest pushed checkpoint.
- [x] Read root and relevant child DOX contracts before edits.
- [x] Search for the previous Claude handoff; record that no checkout-specific transcript was available.
- [x] Reproduce the terminal startup race with a focused test before fixing it.
- [x] Record Python, Rust, CI, GitForge, Aegis, and accessibility audit findings here.
- [x] Capture a scoped Python line/branch coverage baseline and identify untested contracts without counting generated or temporary fixtures.
- [x] Run the full Python suite on Python 3.12 and 3.13 (100 tests each), plus a full coverage run. The Rust Harness later passed format, 22 library tests, 9 process tests, Clippy and release build.

### Phase 1 — Fix current defects and close local quality gaps

- [x] Keep a shell uninitialized until its first prompt is observed.
- [x] Add an independent startup wait deadline and clear command-not-issued feedback.
- [x] Add deterministic regression coverage and update the terminal contract.
- [x] Run the complete Python suite repeatedly; both supported CI versions and the coverage run passed.
- [x] Review current Rust modules and manifests for correctness, parser bounds, root precedence, capability requests, and error handling.
- [x] Identify stale or ambiguous README, plugin-contract, and adapter claims; label implemented behavior separately from proposals.
- [x] Run formatting, tests, Clippy and release builds through backend-fixed Harness; `cargo-machete` reports no unused dependencies.

### Phase 2 — Make verification reproducible locally and in CI

- [x] Add pull request and main-branch CI for Python 3.12/3.13, Rust formatting, locked tests, locked Clippy with warnings denied, and Rust docs with warnings denied.
- [x] Give workflows minimal explicit token permissions, concurrency cancellation where safe, bounded timeouts, and full-SHA-pinned third-party actions. Caches were omitted because this small crate has no measured cache need.
- [x] Validate CI workflow syntax with `actionlint`; the tag release workflow builds a Linux x86_64 binary and checksum.
- [x] Reconcile Harness profile names with backend-fixed: use `a0lite-rust-fmt`, `a0lite-rust-tests`, `a0lite-rust-clippy`, and `cargo-build-release`.
- [!] Add or repair a GitForge pipeline definition and validate it through the service. GitForge reports no authenticated token and hosted listing returned 401; do not invent or expose credentials.
- [!] Add an Aegis repository scan to managed admission with findings triaged by severity. Existing profiles are scoped to other projects and the direct scan was rejected by host admission.
- [x] Remove inherited A0 Lite/PyPI release automation and third-party funding/branding metadata during the Caffeine-cli rename.
- [~] Extend the Linux x86_64 release to more targets and provenance as native runtime coverage grows; release immutability and issue auto-close remain unverified through the available API.

### Phase 3 — Measure and ratchet coverage

- [x] Establish Python line and branch coverage baselines: 80.95%/70.93%, scoped to `a0lite/*`.
- [ ] Establish Rust coverage with an available managed instrumentation profile; the current Harness test, Clippy, and format profiles pass but do not report coverage.
- [ ] Build a behavior-to-test matrix for Python reference contracts and supported Rust parity slices.
- [ ] Add tests for high-risk untested error paths and state transitions before setting per-module thresholds.
- [ ] Set a 99% goal only for meaningful executable production code where the measurement is stable; do not pad coverage with trivial tests or claim docs coverage as a code metric.
- [ ] Define documentation coverage as a traceability matrix: each implemented command, config contract, plugin boundary, and lifecycle rule links to an owning doc and verification.
- [ ] Add coverage reporting and ratcheting to CI once the baseline is reproducible.

### Phase 4 — Rust parity and end-to-end confidence

- [x] Establish the first parity seam: launch argument validation and `pipe --check`, including exact output and exit status under isolated homes.
- [x] Add bounded, read-only plugin manifest parsing and nearest-root discovery tests. Keep this separate from executing plugins.
- [x] Capture a reproducible microbenchmark for the pipe health command. It is not a performance claim for agent turns.
- [x] Port the OpenAI-compatible provider substrate: locked `reqwest`, pooled blocking client, `/models`, SSE text/reasoning/usage/tool deltas, bounded responses and typed retryable errors. Seven loopback contract tests pass.
- [x] Add the first CLI consumer: `models [--json]` loads Caffeine config and process-environment precedence, calls `/models`, and emits compact output. Nonlocal session targets return `session_routing_not_implemented`. Rust process tests cover the launch, model-probe, explicit error, and no-fallback paths.
- [~] Port the config and path layer. Implemented so far: injected root ordering, trust filtering, personal-root mapping, nested JSON merge, `.env` precedence, `$NAME` resolution, personal JSON and `.env` writes. The roots/config/environment differential fixture passes against Python. Still required: exact environment joining/process precedence, launch-only config layering, isolated-chat settings, full write/forget semantics, and error/mode parity. Use `a0lite/core/AGENTS.md`, `a0lite/core/paths.py`, and `a0lite/core/config.py` as the source contract.
- [ ] Port boot and command dispatch: load the enabled feature set once, preserve command names/aliases/options and exit behavior, and match `/help` and unknown-command output. Keep command implementations out of the kernel.
- [x] Port one OpenAI-compatible chat-completions provider and streamed agent turn with bounded structured events and explicit tool grants. The Rust agent turn and provider adapter are transport-independent modules; full Python agent parity remains pending.
- [ ] Port the persistent terminal lifecycle: startup marker, command boundaries, streaming output, timeouts, interruption, cleanup, and bounded structured operational logs. Keep protocol stdout separate from diagnostics.
- [~] Port chat history and lifecycle: bounded atomic transcript persistence, new/resume, and restart behavior are implemented. Clear/export/list, `_extras` parity, isolated settings, cancellation, and concurrent sessions remain pending.
- [ ] Port session routing, the existing JSONL pipe contract, and ACP as adapters over the same request/event interface. Test one-chat-per-process, cancellation, restart, malformed frames, output limits, and socket cleanup.
- [ ] Finish native plugins after the runtime seam exists: declarative config/format rules first; then a versioned JSONL worker protocol, immutable source/tree identity, separate capability grants, resource limits, and an enforceable OS sandbox. Refuse code plugins when the platform cannot enforce isolation.
- [ ] Add a static Python-plugin converter that never imports or runs source. Emit a conversion report for every unsupported hook; allow a temporary Python sidecar only behind an explicit trust decision and the same sandbox.
- [ ] Keep CLI and ACP as the first frontends. Design a local GUI and any remote endpoint only on the stable request/event interface; remote access stays disabled until authenticated transport, session authorization, and capability checks pass.
- [ ] Add unit and differential tests per slice for stdout, stderr, exit status, provider requests, filesystem state, errors, interruption, restart, malformed input, and resource cleanup. Run the Python oracle and Rust candidate from isolated HOME/A0LITE_HOME.
- [ ] Before porting each hot path, measure Python startup, session-ready time, first model request, tool round trip, persistence, and end-to-end time. Use a stub backend for orchestration attribution, then the same live backend for user-visible latency.
- [ ] Add Rust to the shared CLI task campaign only after it passes the same task contract. Reuse its tasks, graders, meter, model, limits, and isolated workspaces. Pair and alternate Python/Rust runs; report first-ready, p50/p95 latency, requests, tokens, tool calls, score, and peak RSS. Keep solo latency separate from concurrent throughput.
- [ ] Test prompt shortening only after full task parity. Change one prompt rule at a time, compare token count and task success on the same fixtures/models, inspect transcripts for changed decisions, and reject any reduction that changes safety or task quality.
- [ ] Evaluate OpenCodifier as an optional structured `DecisionProvider`: schema negotiation, validation, latency, accuracy, cache hits, `verify`, and `abstain` all need fixture coverage. Evaluate Amortyx through the ordinary configured chat-completions provider, with health checks and explicit, measured routing policy.
- [ ] Decide whether to continue optimizing from measured end-to-end attribution. Target at least 20% lower median end-to-end time or 2× faster interactive readiness while preserving task success, tokens, reliability, and tool behavior. If orchestration is a small share of task time, optimize the measured bottleneck first.
- [ ] Publish only the capabilities whose tests, documentation, and task evidence pass; keep unimplemented paths unavailable with stable errors.
- [~] Deliver a local API and complete MCP stdio conformance over the same typed runtime as the CLI. MCP currently supports status, models, and ask without shell access; add cancellation and adversarial frame/provider failure fixtures. Then implement authenticated local API and ACP with session isolation.
- [ ] Add automation output mode: JSON/JSONL events, stable IDs, bounded deltas, explicit status/usage fields, redacted structured logs, and selective summary/knowledge retrieval. Preserve transcript persistence and recovery until parity acceptance says it can be replaced safely.
- [ ] Make Amortyx the exercised local OpenAI-compatible provider path: load its configured endpoint and secret without printing either, compare requests against Python using an HTTP stub, then run paired real-backend tests after health/model checks. Add OpenCodifier as an optional decision route with schema validation, cache/latency metrics and typed `verify`/`abstain` results that return to the caller.
- [ ] Add dynamic script extensions without recompiling. Evaluate Rhai as a pure-data hook language with no ambient I/O, frozen engines, operation/call/data bounds, immutable source hashes and separate approvals. Use a worker process for any plugin needing filesystem, network or shell capabilities; deny on unsupported isolation and provide a static Python-to-declarative/script conversion report.
- [ ] Establish the performance contract: require at least 10x faster local dispatch/routing/serialization paths where the Python baseline is measurable, lower idle RSS and startup-to-ready time, and no task-quality regression. Report model/network wait separately; never promise zero latency or 10x end-to-end when remote inference dominates.
- [ ] Build release assets for Linux x86_64/aarch64, macOS x86_64/arm64 and Windows x86_64/arm64 as the native CLI/service passes target-specific process tests. Build iOS/Android bindings and browser/WASM clients against the authenticated API, and clearly publish their capability matrix. Cross-build and smoke-test each target before listing it as supported.
- [ ] Migrate release automation to `v<semver>.<commit-hash>` Git tags while keeping Cargo's version valid SemVer. Generate concise categorized notes, checksums, SBOM/build provenance and per-platform assets; keep Python/PyPI artifacts separate until compatibility and migration are decided.
- [x] Install `caffeine` and a `caffeine-amortyx` wrapper with separate state homes. Keep provider credentials out of the wrapper until Rust actually sends provider requests. Never replace `a0lite`, `a0`, the Python app tree, or their data.

#### Slice contracts and completion gates

| Slice | Python contract to port | Rust deliverable | Parity gate |
|---|---|---|---|
| Config and trust | `core.paths`, `core.config`, `extensions.session.launch`, config-root rules in root `AGENTS.md` | Injected `Paths` and immutable per-process `Settings`; no hidden reads from the caller's home | Compare roots, merged JSON, `.env`, variable expansion, trust filtering, launch overrides and isolated settings. Verify file contents and permissions after writes. |
| Boot and commands | `core.extensions.load`, `core.commands`, `core.kernel.run`, command registrations in extensions/plugins | One startup loader, command registry, aliases/options, and one dispatcher | Compare command inventory, help text, unknown-command diagnostics, stdout/stderr, exit code, plugin enablement and failure handling. |
| Agent and model | `extensions.agent`, `extensions.llm`, prompt files, provider plugin contracts | Transport-independent turn state, provider traits, streaming events, cancellation and bounded history | Against a local HTTP stub compare request JSON/headers, event order, tool-call decoding, usage counts, retry/error behavior and final transcript. Then compare identical real-provider tasks. |
| Terminal tools and logs | `extensions.tools`, `extensions.terminal`, `extensions.background`, `extensions.progress` | Persistent shell adapter, bounded tool results, structured event sink and human/JSONL renderers | Compare shell reuse, first-prompt readiness, command markers, stdout/stderr capture, timeout/interrupt, cleanup and output limits. Assert secrets and hidden reasoning never enter logs. |
| Chat state | `extensions.chat`, `extensions.compact`, `extensions.title`, JSONL record contracts | Atomic chat store, resume/new/clear, compaction and isolated config snapshots | Compare serialized messages, metadata, timestamps, errors and filesystem effects over create/write/restart/resume/clear cycles. |
| Sessions and transports | `extensions.session`, bundled `pipe` and `acp` plugins | Private session socket plus JSONL pipe and ACP adapters over the shared turn interface | Compare protocol frames, stdout purity, cancellation, one-chat-per-process, reconnect/restart, malformed frames, size limits and socket cleanup. |
| Native plugins | `core.plugins`, plugin manifests, `extensions.plugins`, Python extension hooks | Declarative config/format rules and isolated versioned JSONL workers; static conversion report for legacy Python | Test closest-root replacement, immutable revision/hash approvals, separate capability grants, sandbox refusal, worker time/memory/message limits, crash handling and conversion coverage. No plugin code runs in-process. |
| Frontends and stack adapters | CLI/ACP behavior; OpenCodifier and Amortyx contracts in `src/STACK_ADAPTERS.md` | CLI, local API, MCP, ACP and GUI over one typed runtime; authenticated remote access | Verify request authorization and session isolation. OpenCodifier must validate schemas and preserve `verify`/`abstain`; provider failures must report route, code and retryability without implicit provider switching. Remote access remains disabled until authenticated. |
| Platform and releases | Existing Python launcher behavior and Rust capability matrix | Standalone desktop/server binaries; mobile/browser clients to the same authenticated service | Cross-target build and smoke checks; no target is advertised without its platform capability and security tests. Tags use `v<semver>.<hash>` and assets have checksums/provenance. |

Every slice closes only when its Python source contract is listed, the Python oracle and Rust candidate use the same isolated fixture, unit and process-level tests pass through the shared Harness, and the owning `AGENTS.md` is current. Keep the Python command runnable through the parity period. Promote a command to supported only after its success and failure cases pass; remove the Python reference only after the whole supported matrix and task campaign pass.

#### Immediate next work package

1. Treat the just-released `models` probe as the provider boundary. Expand differential config fixtures for malformed JSON, missing files, empty and quoted `.env` values, invalid NUL bytes, inherited environment variables, launch overrides, and exact persisted file bytes/modes. Keep all state in temporary homes.
2. Complete config/path parity: isolated-chat selection, save/forget, atomic writes and permissions, plus symlink, missing-root, root `/`, relative `A0LITE_HOME`, and paths containing spaces.
3. Build one native agent turn behind a shared typed request/event interface. Preserve the Python prompt and request bytes first; compare streamed text, reasoning, usage, tool-call decoding, errors, cancellation, bounded history and final transcript against loopback fixtures.
4. Run the Python reference suite and managed `a0lite-rust-fmt`, `a0lite-rust-tests`, `a0lite-rust-clippy`, and `cargo-build-release` profiles for each parity slice. Publish only after these pass; keep the release notes explicit about implemented commands.
5. Complete the 35-command inventory's side-effect/error fields and enabled-plugin variants. Port the registry before command bodies, then implement `/help`, aliases, unknown-command behavior, and argument normalization; compare exact output before expanding command coverage.
6. Add terminal execution after the turn contract: persistent shell, bounded output, timeout/interrupt, readiness, cleanup, and structured redacted logs. Differential-test it against the Python terminal behavior.
7. Implement local MCP stdio and API adapters over the same dispatcher, then ACP. Keep remote listeners disabled until authentication and session isolation tests pass.
8. Wire declared config/format extensions first. Add script conversion tooling and capability-bearing workers only with deny-by-default grants, immutable hash approvals, OS isolation and hard resource limits.
9. Integrate Amortyx as a normal provider and OpenCodifier as a schema-validated decision adapter that returns explicit verify/abstain outcomes. Measure `llm.asm` only behind the provider interface; report selected-route failures without implicit failover.
10. Run identical task campaigns and separate dispatch/provider/tool-startup benchmarks; measure peak RSS, binary size, dependency tree, startup, p50/p95 latency and task success. Do not use the old `pipe --check` microbenchmark as an agent speedup claim.
11. Add GUI, authenticated remote access, and platform builds only after shared runtime parity. Ship mobile/browser as reduced-capability clients; maintain parallel versioned installs and release checksums/provenance.

### Phase 5 — Documentation, accessibility, and release readiness

- [ ] Review root/child DOX indexes and every user-facing setup, security, plugin, release, and developer workflow claim for consistency.
- [ ] Remove stale or duplicate material; give each durable domain a clear owning file and keep planned architecture visibly separate from shipped contracts.
- [ ] Check terminal operation without mouse interaction, with narrow/resized windows, high contrast/no color, and screen-reader-friendly output where supported.
- [ ] If a web frontend is added, scope WCAG 2.1 conformance and test all applicable A, AA, and AAA criteria; do not claim AAA for a terminal-only product.
- [ ] Release only after parity gates, CI, security review, docs, and maintainer checklist pass on the release branch; deployment is currently not applicable.

## Acceptance gates

1. Every checked-in verification command is available, documented, and passes locally or through the managed runner.
2. CI runs on pull requests with least privilege and immutable action references; release and package publishing remain gated to the release path.
3. No security-critical Aegis finding remains unresolved; all other findings have a linked fix or explicit rationale.
4. Every Rust supported path has a documented Python comparison contract and differential test before it is called parity.
5. Coverage reports are reproducible, scoped, and ratcheted; thresholds reflect meaningful code rather than generated or trivial paths.
6. All implemented commands, config, plugin boundaries, lifecycle rules, and recovery behavior have a current owning document and verification pointer.
7. The local 10x target is measured separately for dispatch, routing, serialization, tool startup, and ready-time; end-to-end quality and latency are compared on identical tasks and backends.
8. CLI/API/MCP/ACP/GUI adapters share one authorization and runtime path, and every shipped target has a tested capability matrix.
9. Preview installation is parallel, reversible and leaves the Python installation and user data untouched. Release tags, artifacts, checksums and notes identify the exact source commit.

## Research references

Checked 2026-12-17:

- [GitHub Actions secure use reference](https://docs.github.com/en/actions/reference/security/secure-use): full-length commit SHA is the immutable action reference; minimize workflow permissions and restrict untrusted contexts.
- [BurntSushi/ripgrep CI](https://raw.githubusercontent.com/BurntSushi/ripgrep/master/.github/workflows/ci.yml): explicit read-only workflow permissions and separate CI triggers.
- [Astral uv CI](https://raw.githubusercontent.com/astral-sh/uv/main/.github/workflows/ci.yml): explicit permissions and concurrency scoped to the workflow/ref.
- [Cargo continuous integration guide](https://doc.rust-lang.org/cargo/guide/continuous-integration.html): use locked builds for reproducibility, Clippy for linting, and treat warning policy/toolchain updates deliberately.
- [Cargo `--locked` documentation](https://doc.rust-lang.org/cargo/commands/cargo.html#manifest-options): fails if dependency resolution would alter the checked-in lockfile.
- [W3C WCAG 2.1 Recommendation](https://www.w3.org/TR/WCAG21/): AAA includes keyboard access without exceptions and enhanced contrast; conformance applies to web content, not a terminal CLI by itself.
- [Rhai operation limits](https://rhai.rs/book/safety/max-operations.html), [sandbox model](https://rhai.rs/book/safety/sandbox.html), and [feature controls](https://rhai.rs/book/start/features.html): candidate script hooks can disable ambient modules and enforce operation limits; host-registered functions still define the actual capability boundary.
- [Wasmtime security model](https://docs.wasmtime.dev/security.html): candidate worker isolation uses capability-scoped filesystem access; resource and OS sandbox limits still need independent enforcement and tests.

