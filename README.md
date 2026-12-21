# Caffeine-cli

Caffeine-cli is a Rust agent runtime. The retained Python A0 Lite source is its behavior reference, not the product runtime.

## Current release

The [official release page](https://github.com/aliasfoxkde/caffeine-cli/releases) contains earlier Linux binaries that predate current source. The native CLI supports `caffeine chat [--tools] [--jsonl] [<id>]`, one-shot `caffeine ask [--tools] [--jsonl] <text>`, `config`, `provider`, `model`, `models`, `status`, `help`, `mcp`, and `pipe --check`. Bare `caffeine` starts a new interactive chat. Chat history is stored under `$CAFFEINE_HOME/chats` (default `~/.caffeine-cli/chats`) and can be resumed with `caffeine chat <id>`. Ctrl-C cancels an active CLI turn; partial assistant output is not saved, and a granted terminal process tree is terminated. Local shell access requires the explicit `--tools` option for that invocation; MCP ask calls do not grant it. API, ACP, and plugin execution are not implemented. Unsupported commands return a stable error and are never handed to Python.

Verify the downloaded binary and install it on `PATH`:

```sh
grep 'caffeine-linux-x86_64$' SHA256SUMS | sha256sum --check -
install -m 0755 caffeine-linux-x86_64 ~/.local/bin/caffeine
caffeine --version
caffeine pipe --check
caffeine status --json
```

Configure a provider in `$CAFFEINE_HOME/config/.a0lite/config.json` and its `.env`, or pass process-local JSON with `--config='<object>'`. `caffeine provider [name]` shows or selects a configured provider; changing providers clears the prior model. `caffeine model [id]` shows or selects a model ID. `caffeine models` lists IDs offered by the selected provider. Run `caffeine chat` for an interactive session or `caffeine chat --jsonl` for machine-readable events. The session ID is printed to stderr in human mode and included in the initial JSONL event. Resume it with `caffeine chat <id>` or `caffeine chat resume <id>`. Use `caffeine chat list`, `caffeine chat export <id>`, and `caffeine chat clear <id>` to manage stored history. Type `exit` or `quit` to leave. `caffeine ask "..."` sends a stateless turn.

To keep launch overrides with a chat across restarts, start it with `caffeine --isolated --config='{"model":"provider/model"}' chat`. The saved override file is private to that chat; later process-local `--config` values take precedence for that invocation. Without `--isolated`, `--config` applies only to the current process.

Manage the personal config layer with JSON Pointer paths. `show` and `get` redact likely secret fields; `set` and `forget` only change the personal layer, use atomic locked writes, and never edit project-shared settings:

```sh
caffeine config show
caffeine config get /model
caffeine config set /model '"provider/model"'
caffeine config set /providers/local/url '"https://api.example/v1"'
caffeine config set /providers/local/key '"$LOCAL_API_KEY"'
caffeine config forget /providers/local/key
```

Configuration writes are capped at 1 MiB. JSON Pointer escapes use `~1` for `/` and `~0` for `~`; array paths use numeric indexes and `-` to append.

Manage personal `.env` credentials without placing secret values in process arguments:

```sh
read -rs -p 'API key: ' LOCAL_API_KEY
printf '\n'
printf '%s\n' "$LOCAL_API_KEY" | caffeine config env set LOCAL_API_KEY --stdin
unset LOCAL_API_KEY
caffeine config env show
caffeine config env get LOCAL_API_KEY
caffeine config env forget LOCAL_API_KEY
```

Environment values are never printed; `show` and `get` report only redacted values. Writes are locked, atomic, private, and limited to the personal `.env` file.

Run `caffeine mcp` to serve the MCP stdio transport. It supports the [2026-07-28 stateless protocol](https://modelcontextprotocol.io/specification/2026-07-28) and the 2025-11-25 initialize handshake, and advertises `caffeine_status`, `caffeine_models`, and `caffeine_ask`. MCP ask calls do not enable local shell execution; shell tools remain available only through an explicit CLI `--tools` grant. Configure this command as a stdio server in the MCP client.

Native Rust state uses a separate `$HOME/.caffeine-cli` directory. `caffeine models` reads `$CAFFEINE_HOME/config/.a0lite/config.json` and its `.env`; process environment values take precedence. `caffeine-amortyx` is a separate direct client for the Fedora (`192.168.0.202:8082`) and T5500 (`192.168.0.203:8082`) model endpoints; it does not invoke `caffeine`. Run `caffeine-amortyx models` to view live catalogs, `caffeine-amortyx select fedora Turbo` to save a route, and `caffeine-amortyx ask '...'` to call it. It stores only the chosen backend/model in `$CAFFEINE_AMORTYX_HOME/selection.json` (default `~/.caffeine-amortyx/selection.json`).

## Build and verify

```sh
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit cargo-build-release --cwd "$PWD" --timeout 3600
uv run python -m unittest discover -t . tests
```

Use the backend-fixed Harness profiles `a0lite-rust-fmt`, `a0lite-rust-tests`, `a0lite-rust-clippy`, and `cargo-build-release` for Rust work, then wait for each returned job ID. The tagged release workflow stages a draft with Linux x86_64 binary and `.deb`, Windows x86_64, macOS Intel, macOS Apple Silicon, and checksums after all builds succeed. Review the draft, enable immutable releases, then publish it. Published immutable releases still contain the legacy `caffeine-amortyx` asset; new releases omit it.

## Measured smoke path

On Linux x86_64, the current release's `pipe --check` matched Python stdout, stderr and exit status across 11 interleaved runs. Rust measured 2.062 ms median / 2.682 ms p95 and 364 KiB median sampled RSS; Python measured 159.286 ms / 168.809 ms and 29,616 KiB. This is a process-start health check, not an agent-turn or task-quality result. The 5 ms sampler can miss short-lived peaks. See [full measurements](tests/benchmarks/REPORT.md).

## Project map

- [Quality plan](docs/QUALITY_PLAN.md) — implementation status and parity gates.
- [AI workflow](docs/AI_WORKFLOW.md) — repository workflow for agents.
- [Architecture and stack adapters](src/STACK_ADAPTERS.md) — Amortyx, OpenCodifier, and `llm.asm`.
- [Plugin safety contract](src/PLUGIN_CONTRACT.md) — extension trust and isolation.
- [Upstream audit](docs/UPSTREAM_AUDIT.md) — fixes to translate from the original A0 Lite source.
- [Security policy](SECURITY.md) — private vulnerability reporting and supported versions.
- [Security model](docs/SECURITY_MODEL.md) — current runtime, extension, secret, CI and release boundaries.
- [Wiki](https://github.com/aliasfoxkde/caffeine-cli/wiki) — usage and operations reference.
