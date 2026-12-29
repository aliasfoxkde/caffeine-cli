# Tests DOX

## Purpose

Contract tests for the Python reference and the Rust parity boundary. Python modules cover kernel dispatch, UI, chats, commands, tools, plugins, skills, config, model APIs, ACP and updates. `rust_parity.rs` covers native launch validation and pipe health, bounded JSON help/status, provider models and turns, bare chat startup without Python fallback, multi-process chat resume over a loopback provider, isolated chat config persistence, list/export/clear operations, legacy and modern MCP stdio discovery/tool/status/ask calls over a loopback provider, explicit unsupported/session errors, and the local Amortyx wrapper. Rust unit tests cover private chat storage/settings/metadata, corruption recovery, exclusive per-chat process locks, ID/symlink validation, prompt assembly with trusted project instructions, session routing, config-root precedence and trust filtering, bounded plugin manifest parsing, legacy metadata, capability denial, provider headers/model ordering/stream events/error classes, nearest-root discovery and oversized-file rejection, unanswered tool-call rejection, params/reasoning updates, and terminal cancellation. Parity tests also cover executable-relative resource lookup for a relocated binary, failed tool turns that save matching results and resume, SIGINT cancellation of stalled providers and running terminal tools, MCP cancellation without a response, chat metadata, interactive chat commands, params/reasoning, cwd, chat title, loopback API authentication/session turns, ACP initialize/new/resume/prompt/config flows, trust/init/info/cleanup/plugins/tips/sessions operations, plugin conversion reports, and context/compact commands.

## Local Contracts

- Python contract tests use standard library `unittest` and never reach the network. Rust provider tests may use a loopback-only HTTP fixture; no test contacts an external service. Keep the opt-in Docker benchmarks outside test discovery.
- Rust unit and parity tests run through the Cargo Harness profiles; parity subprocesses use a temporary `HOME`, `CAFFEINE_HOME`, and `A0LITE_HOME` and make no network requests. Tests that need bundled prompt/config resources pass the repository's `a0lite/` root through `CAFFEINE_INSTALL_ROOT`, because Harness build artifacts may live outside the checkout. Native config process tests verify persisted writes, file privacy, and secret redaction.
- The Windows CI job runs the platform-specific drive-anchor contract for mirrored personal config paths.
- `tests/test_caffeine_amortyx.py` validates the standalone local router wrapper against loopback model, status, and chat endpoints, including independent partial catalog results, the 64 KiB UTF-8 prompt limit, and its separation from `caffeine`.
- API parity fixtures cover a client disconnect during a stalled provider request and during an enabled terminal tool call. They verify session unlock; the tool-call fixture also verifies termination of the shell and its child process. Provider-socket teardown is covered separately by the provider unit fixture.
- Authenticated API session cancellation returns a stable conflict when idle, then cancels an active tool turn, terminates its process tree, and releases the session lock.
- Authenticated API stateless-turn cancellation uses a bounded caller request ID, cancels the matching provider request, returns a stable conflict when idle, and rejects duplicate IDs without affecting another request ID.
- A second API turn for an active session returns HTTP 409 `session_busy` before chat persistence is opened a second time.
- API session isolation sends a private marker in session A, then verifies session B's provider request and stored messages contain no marker from A.
- API cancellation registry unit coverage verifies different session IDs stay isolated, duplicate active turns are rejected, and completed turns unregister.
- API integration cancellation coverage keeps a stalled session A provider request open while canceling concurrent session B, then verifies A remains independently cancelable.
- ACP process coverage parses each stdout line as JSON-RPC, drains stdout after shutdown, and rejects any non-protocol output.
- Unix API lifecycle parity sends SIGINT and SIGTERM to isolated server subprocesses and verifies each server exits successfully.
- API capacity coverage holds 32 incomplete loopback requests open, verifies the next connection receives 503, then verifies the server accepts an authenticated request after those clients disconnect.
- Set `HOME` to the temporary home when testing shared skills so `~/.agents/skills` stays isolated.
- `tests/__init__.py` puts `a0lite/` on the import path, so the tests import `core` and `extensions` as A0 Lite does; they are therefore run from the repository with `-t .`.
- Tests that register extensions clear `core.extensions._before`, `_after` and `_wrap` afterwards; tests that call `load()` restore `sys.modules` and run in a temporary home. A test that uses a project's `.a0lite` or `AGENTS.md` trusts the folder first, with `core.paths.set_trust`. The global config of a test is `paths.personal()` in its temporary home. Every test starts as a process that has read no config (`core.config.layers` is `None`); one that writes a `config.json` by hand after the config was read sets it to `None` again, as a restart.

## Verification

- `uv run python -m unittest discover -t . tests`, from the repository
- Managed Rust Harness profiles: `a0lite-rust-fmt`, `a0lite-rust-tests`, and `a0lite-rust-clippy`; use `cargo-build-release` for release builds. Submit through `/home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py` with an absolute repository path.
- Do not run Cargo directly; it bypasses the shared Harness resource lease.

## Child DOX Index

- [benchmarks/AGENTS.md](benchmarks/AGENTS.md) owns the README comparison, fixtures, Docker runs and measurements. Contract tests stay here.
