# Tests DOX

## Purpose

Contract tests for the Python reference, standalone shell wrapper, and Rust parity boundary. Python modules cover kernel dispatch, UI, chats, commands, tools, plugins, skills, config, model APIs, ACP and updates. `test_caffeine_amortyx.py` verifies direct model discovery, selection persistence, compact completion output, and no invocation of the base `caffeine` command using loopback HTTP. `rust_parity.rs` covers native launch validation and pipe health, bounded JSON help/status, provider models and turns, bare chat startup without Python fallback, multi-process chat resume over a loopback provider, isolated chat config persistence, list/export/clear operations, legacy and modern MCP stdio discovery/tool/status/ask calls over a loopback provider, and explicit unsupported/session errors. Rust unit tests cover private chat storage/settings, corruption recovery, exclusive per-chat process locks, ID/symlink validation, prompt assembly with trusted project instructions, session routing, config-root precedence and trust filtering, bounded plugin manifest parsing, legacy metadata, capability denial, provider headers/model ordering/stream events/error classes, nearest-root discovery and oversized-file rejection.

## Local Contracts

- Python contract tests use standard library `unittest` and never reach the network. Rust provider tests may use a loopback-only HTTP fixture; no test contacts an external service. Keep the opt-in Docker benchmarks outside test discovery.
- Rust unit and parity tests run through the Cargo Harness profiles; parity subprocesses use a temporary `HOME`, `CAFFEINE_HOME`, and `A0LITE_HOME` and make no external network requests. The wrapper contract test overrides both endpoints to a loopback fixture and runs from an isolated state home. Native config process tests verify persisted JSON and `.env` writes, file privacy, and secret redaction; credential fixtures must be synthetic and passed through stdin. Cancellation tests use loopback providers and verify Ctrl-C exit/events plus termination of an explicitly granted terminal process tree.
- The Windows CI job runs the platform-specific drive-anchor contract for mirrored personal config paths.
- Set `HOME` to the temporary home when testing shared skills so `~/.agents/skills` stays isolated.
- `tests/__init__.py` puts `a0lite/` on the import path, so the tests import `core` and `extensions` as A0 Lite does; they are therefore run from the repository with `-t .`.
- Tests that register extensions clear `core.extensions._before`, `_after` and `_wrap` afterwards; tests that call `load()` restore `sys.modules` and run in a temporary home. A test that uses a project's `.a0lite` or `AGENTS.md` trusts the folder first, with `core.paths.set_trust`. The global config of a test is `paths.personal()` in its temporary home. Every test starts as a process that has read no config (`core.config.layers` is `None`); one that writes a `config.json` by hand after the config was read sets it to `None` again, as a restart.

## Verification

- `uv run python -m unittest discover -t . tests`, from the repository
- Managed Rust Harness profiles: `a0lite-rust-fmt`, `a0lite-rust-tests`, and `a0lite-rust-clippy`; use `cargo-build-release` for release builds. Submit through `/home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py` with an absolute repository path.
- Do not run Cargo directly; it bypasses the shared Harness resource lease.

## Child DOX Index

- [benchmarks/AGENTS.md](benchmarks/AGENTS.md) owns the README comparison, fixtures, Docker runs and measurements. Contract tests stay here.
