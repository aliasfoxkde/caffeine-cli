# Caffeine-cli Rust Runtime

## Purpose

Native Caffeine-cli runtime, developed alongside the retained Python A0 Lite behavioral reference.

## Ownership

- `lib.rs` exposes Rust runtime modules. The Cargo package is `caffeine-cli`, library crate `caffeine_cli`, executable `caffeine`.
- `cli.rs` owns launch argument parsing, command alias normalization, session target selection and launch configuration.
- `commands.rs` owns the current bounded command catalog and human/JSON help, including native provider/model selection and provider model discovery. Entries describe supported behavior only; a future trusted extension loader may add entries.
- `config.rs` owns nested JSON merge, bounded `.env` parsing/secret writes and variable resolution, plus atomic multi-setting writes.
- `atomic_file.rs` owns private same-directory atomic replacement for persistent native settings and chat files.
- `paths.rs` owns config-root resolution, project trust filtering and personal-root mapping.
- `plugins.rs` owns read-only plugin discovery, bounded manifest parsing, capability validation, and unknown-field preservation.
- `provider.rs` owns the OpenAI-compatible HTTP client contract: config decoding, resolved headers, model listing, cancellable streamed chat-completion events, and typed retryability.
- `selection.rs` owns native configured-provider validation and typed model/provider selection updates; `main.rs` persists prepared updates through the trusted config writer.
- `agent.rs` owns trusted prompt assembly, bounded provider/tool turn orchestration, tool-call decoding, and structured turn events.
- `chat_store.rs` owns private bounded chat history/settings, atomic persistence, validated listing, explicit-ID deletion, and per-chat OS locks under the native state home.
- `terminal.rs` owns the opt-in local shell process boundary, fixed cwd, process-group timeout/cancellation, and bounded stdout/stderr capture.
- `main.rs` owns native command dispatch, capability reporting and stable CLI/JSONL error codes. It never launches the Python reference.
- `Cargo.toml` owns Rust dependencies and release profile.
- `PLUGIN_CONTRACT.md` owns the Rust plugin package, trust, isolation, and Python conversion contract.
- `STACK_ADAPTERS.md` owns the OpenCodifier, Amortyx, and frontend adapter boundaries.

## Local Contracts

- Keep the Python implementation in `a0lite/` as a reference oracle until each Rust behavior is verified. Inspect later reference fixes through the procedure in `docs/UPSTREAM_AUDIT.md`; do not merge the source wholesale.
- Add dependencies only for a concrete runtime need; lock them and verify the release artifact's runtime linkage.
- Preserve the CLI contract before changing user-visible behavior. Compare reference and Rust outputs with isolated state.
- Keep front ends transport-independent. CLI and ACP are clients of the same request/event model; remote access must be authenticated and deny capabilities by default.
- Use OpenCodifier only for typed decisions and preserve its verify/abstain outcomes; use Amortyx through the normal chat-completions provider contract.
- Third-party extensions use a versioned declarative manifest and, for code, a constrained worker process. Never load arbitrary native libraries into the agent process.
- Plugin approval is bound to an immutable source revision and content hash; requested capabilities are separately granted by the user and default to denied.
- Keep model prompts unchanged until task-quality and token measurements show a safe improvement.
- Keep local Python reference state and Caffeine-cli state separate; the native default home must never alias `~/.a0lite`.
- Bare `caffeine` starts a persistent interactive chat; `caffeine chat <id>` resumes one. `/exit` and `/quit` end the loop. JSONL mode emits session lifecycle and turn events. Neither path launches Python. The retained Python executable is run explicitly as `a0lite` and is used as a test oracle.
- `CAFFEINE_HOME` overrides native state; otherwise it is `$HOME/.caffeine-cli`. Native commands do not read or inherit `A0LITE_HOME` as a state override.
- Startup loads trusted config roots once and overlays `--config` into the process snapshot. New `--isolated` chats persist only their launch override object as private `config.json`; resume merges that layer above current trusted roots, then applies any process-local launch override. `.env` values remain in the snapshot and are never printed.
- The native `models` command overlays inherited process variables over merged `.env` values before resolving provider keys and headers; process environment precedence matches the Python reference. It lists only the configured chat-completions provider. Nonlocal session targets fail with `session_routing_not_implemented`.
- `ask` sends a stateless turn; `chat` sends repeated turns using a persistent per-chat message history. Both stream text or compact JSONL events, keep reasoning private, apply configured per-model body fields, and report provider usage. Ctrl-C cancels active CLI provider requests; chat persists the user turn without a partial assistant message and resumes its prompt. If a granted terminal command is active, cancellation terminates its process tree. Local shell execution is disabled by default and requires explicit `--tools`; this grants the provider's `terminal` tool the current user's OS permissions in the current working directory. Each command has a 64 KiB input cap, 64 KiB stdout/stderr caps, a 120 second deadline, and process-tree termination on timeout or cancellation. Tool rounds and calls are bounded. Chat history is capped at 10,000 messages and 16 MiB, stored with restrictive permissions and atomic replacement. Chat list/clear/export are implemented. Each chat has an exclusive process lock; an open chat cannot be resumed or cleared by another process. Lock files remain under `chats/.locks` after chat deletion. MCP request cancellation and graceful shutdown remain unimplemented. JSONL failures are explicit events with stable codes and retryability; provider retries are not automatic because a stream may already have emitted partial output.
- `status [--json]` reports implemented and unavailable capabilities without probing the network or exposing configuration values.
- `mcp` runs MCP 2026-07-28 stateless discovery/request envelopes and the 2025-11-25 initialize handshake over bounded JSON-RPC stdio frames. It exposes status, model listing, and prompt-only `ask`; MCP calls cannot grant terminal execution. The adapter calls the shared turn service in-process, caps ask output at 2 MiB, and inherits the provider's 10-minute request timeout. Request cancellation and graceful shutdown are not implemented. Keep protocol stdout limited to JSON-RPC responses.
- `config show|get|set|forget` reads the merged trusted settings snapshot with secret fields redacted and writes only to the personal config layer. Writes are JSON Pointer based, locked, bounded to 1 MiB, atomic, and private; array indexes follow JSON Pointer syntax.
- `config env show|get|forget` reads the personal `.env` layer and always redacts values. `config env set <name> --stdin` accepts one UTF-8 line up to 64 KiB, validates the variable name, preserves unrelated lines, and writes under the same config-root lock with atomic private replacement.
- The provider client uses cancellable async HTTP operations behind synchronous runtime entry points. It reuses one pooled HTTP client, performs no automatic retries, caps error bodies at 500 bytes and model bodies/SSE lines at 8 MiB, and redacts configured secrets from provider error text.
- AI/automation adapters use bounded machine-readable events and the shared runtime; do not add unbounded transcript dumps to default responses.
- Gate platform claims on the actual capability matrix. Mobile/WASM clients do not claim local shell parity.

## Work Guidance

Build in parity slices: launch/config, commands and agent loop, tools, persisted chats, session/ACP transports, then plugin migration. Record/replay the Python oracle against Rust fixtures; never use runtime fallback to mask a missing port.

## Verification

- Submit the managed Harness profiles `a0lite-rust-fmt`, `a0lite-rust-tests`, and `a0lite-rust-clippy` from the repository root; use `cargo-build-release` for release builds.
- Do not invoke Cargo directly; it bypasses the shared Harness resource lease.

## Child DOX Index

None. `PLUGIN_CONTRACT.md` is a file-level contract owned here.
