# Caffeine-cli

Caffeine-cli is a Rust agent runtime. The retained Python A0 Lite source is its behavior reference, not the product runtime.

## Current release

The [official release page](https://github.com/aliasfoxkde/caffeine-cli/releases) has published v0.1.0. The v0.1.4 draft tag is `v0.1.4.e70ec626124d3b20a4ad1b94e9b281ceea5350f5`. It contains Linux x86_64 binary and DEB, Windows x86_64 executable, macOS Intel and Apple Silicon binaries, and `SHA256SUMS`. Every checksum passed locally. Linux passed version, pipe, and status smoke checks; the DEB payload matches the standalone binary. Windows and macOS cross-builds passed; native smoke tests remain pending. The draft remains unpublished while the release policy is being restored. Earlier drafts remain available.

`~/.local/bin/caffeine` points to the locally verified v0.1.4 draft binary; v0.1.3 and older builds remain installed alongside it. Python `a0lite` and its state remain separate. The runtime supports `chat [--tools] [--jsonl] [<id>]`, one-shot `ask [--tools] [--jsonl] <text>`, `cleanup`, `compact`, `config`, `context`, `cwd`, `info`, `init`, `provider`, `model`, `models`, `params`, `plugins`, `reasoning` (aliases `thinking`/`effort`), `sessions`, `status`, `tips`, `trust`, `help`, `mcp`, `acp`, `serve`, and `pipe --check`. Bare `caffeine` starts a new chat. Chat history is stored under `$CAFFEINE_HOME/chats` (default `~/.caffeine-cli/chats`) and resumes with `caffeine chat <id>`. Shell access requires the explicit `--tools` option; MCP and ACP calls do not grant it. Plugin execution and external session routing are not implemented. The local API and ACP stdio transport are native, and API turns cancel when the client disconnects. Unsupported commands return a stable error and are never handed to Python.

Verify the downloaded binary and install it on `PATH`:

```sh
grep 'caffeine-linux-x86_64$' SHA256SUMS | sha256sum --check -
install -m 0755 caffeine-linux-x86_64 ~/.local/bin/caffeine
caffeine --version
caffeine pipe --check
caffeine status --json
```

Configure a provider in `$CAFFEINE_HOME/config/.a0lite/config.json` and its `.env`, or pass process-local JSON with `--config='<object>'`. `caffeine provider [name]` shows or selects a configured provider; changing providers clears the prior model. `caffeine model [id]` shows or selects a model ID. `caffeine models` lists IDs offered by the selected provider. Run `caffeine chat` for an interactive session or `caffeine chat --jsonl` for machine-readable events. The session ID is printed to stderr in human mode and included in the initial JSONL event. Resume it with `caffeine chat <id>` or `caffeine chat resume <id>`. Use `caffeine chat list`, `caffeine chat export <id>`, `caffeine chat clear <id>`, and `caffeine chat title <id> [<text...>]` to manage stored history. Chat metadata records the provider, model, last update time, turn count, cumulative usage, and title. Type `exit` or `quit` to leave. Press Ctrl-C during a turn to cancel; a stalled provider request stops, a running `--tools` command is terminated, and any interrupted tool result is saved consistently. Inside a chat, `/help`, `/continue`, `/params`, `/reasoning`, `/model`, `/provider`, `/title`, and `/cwd` are available. `caffeine ask "..."` sends a stateless turn.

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

Manage personal `.env` credentials without putting values in process arguments. `set` reads one value from stdin; `show` and `get` redact values:

```sh
read -rs -p 'API key: ' LOCAL_API_KEY
printf '\n'
printf '%s\n' "$LOCAL_API_KEY" | caffeine config env set LOCAL_API_KEY --stdin
unset LOCAL_API_KEY
caffeine config env show
caffeine config env forget LOCAL_API_KEY
```

Manage project trust and local configuration with `caffeine trust [off]`, `caffeine init [shared]`, and `caffeine info [--json]`. `caffeine plugins [list] [--json]` shows discovered plugin manifests; `plugins on|off <author/repo>` changes discovery switches, and `plugins inspect <absolute-path> [--json]` reports Python hooks and capabilities for manual conversion review. Plugin execution remains disabled. `caffeine sessions` lists chats locked by another process, `caffeine tips` lists tips from trusted roots, and `caffeine cleanup [days]` deletes old chats. Context commands are `caffeine context [<compact at> <limit>] [--json]`, `caffeine compact <id> [what to keep]`, and the interactive `/context` and `/compact` commands.

Run `caffeine mcp` to serve the MCP stdio transport. It supports the [2026-07-28 stateless protocol](https://modelcontextprotocol.io/specification/2026-07-28) and the 2025-11-25 initialize handshake, and advertises `caffeine_status`, `caffeine_models`, and `caffeine_ask`. MCP ask calls do not enable local shell execution; shell tools remain available only through an explicit CLI `--tools` grant. Configure this command as a stdio server in the MCP client. An MCP `notifications/cancelled` request stops an in-flight ask or model call and suppresses its response.

Run `caffeine acp` to serve the Agent Client Protocol over stdio. It supports `initialize`, `session/new`, `session/resume`, `session/prompt`, `session/cancel`, and `session/set_config_option` for the model. Run `caffeine serve [--port <port>] [--allow-tools]` to start the loopback-only HTTP API at `127.0.0.1` with a bearer token. Set `CAFFEINE_API_TOKEN` (at least 16 characters) or let the server generate one and print it to stderr. Requests use `Authorization: Bearer <token>` and are limited to 1 MiB. The API exposes `/v1/status`, `/v1/models`, `/v1/turn`, `/v1/turns/<request-id>`, `/v1/turns/<request-id>/cancel`, `/v1/sessions`, `/v1/sessions/<id>`, `/v1/sessions/<id>/turns`, and `/v1/sessions/<id>/cancel`. Stateless IDs are 1–128 ASCII letters, digits, hyphens, or underscores. A second active turn for the same stateless request ID or session returns 409 (`request_busy` or `session_busy`). Cancel routes return 200 for an active turn and 409 with `session_not_running` or `request_not_running` when idle. Both stateless turn routes cancel on client disconnect. Local shell execution through the API requires `--allow-tools` at server start.

Native Rust state uses a separate `$HOME/.caffeine-cli` directory. `caffeine models` reads `$CAFFEINE_HOME/config/.a0lite/config.json` and its `.env`; process environment values take precedence. The machine-local `caffeine-amortyx` wrapper is a separate direct client for Fedora (`192.168.0.202:8082`) and T5500 (`192.168.0.203:8082`); `caffeine-amortyx models` probes both catalogs independently, reports per-backend failures, and exits 2 if either is unavailable. Select one with `caffeine-amortyx select <fedora|t5500> <model-id>`, check service and catalog state with `caffeine-amortyx status [--json]`, then send requests with `caffeine-amortyx ask <prompt>`. It uses its own state home and never invokes `caffeine`. Neither launcher replaces `a0lite` or `a0`.

## Build and verify

```sh
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit cargo-build-release --cwd "$PWD" --timeout 3600
uv run python -m unittest discover -t . tests
```

Use the backend-fixed Harness profiles `a0lite-rust-fmt`, `a0lite-rust-tests`, `a0lite-rust-clippy`, and `cargo-build-release` for Rust work, then wait for each returned job ID. The release workflow stages a draft with Linux x86_64 binary and `.deb`, Windows x86_64, macOS Intel, macOS Apple Silicon, and checksums after all builds succeed. A queued or failed tag run can be restarted from Actions by dispatching the workflow with the exact existing release tag; source-tag validation still applies. Review the draft, enable immutable releases, then publish it. New official releases omit the setup-specific `caffeine-amortyx` wrapper.

## Measured smoke path

On Linux x86_64, the staged v0.1.4 `help` startup comparison measured Rust at 1.942 ms median / 2.691 ms p95 and 476 KiB median sampled RSS; Python measured 205.140 ms / 256.888 ms and 27,968 KiB across 31 interleaved runs. Rust was 105.6× faster at the median on this no-model command. Output differs, so this is not parity evidence; the 1 ms RSS sampler can miss short-lived peaks. A 31-run `pipe --check` comparison matched Python stdout, stderr, and exit status in every run; Rust measured 1.784 ms median / 2.986 ms p95 and 440 KiB median sampled RSS versus Python's 119.432 ms / 137.436 ms and 27,884 KiB. One live Fedora inference completed in 0.872 s and one explicit terminal-tool turn in 1.319 s; an isolated API status smoke returned 401 unauthenticated and 200 authenticated. The single agent timings include model wait and are not benchmarks. See [full measurements](tests/benchmarks/REPORT.md).

## Project map

- [Quality plan](docs/QUALITY_PLAN.md) — implementation status and parity gates.
- [AI workflow](docs/AI_WORKFLOW.md) — repository workflow for agents.
- [Architecture and stack adapters](src/STACK_ADAPTERS.md) — Amortyx, OpenCodifier, and `llm.asm`.
- [Plugin safety contract](src/PLUGIN_CONTRACT.md) — extension trust and isolation.
- [Upstream audit](docs/UPSTREAM_AUDIT.md) — fixes to translate from the original A0 Lite source.
- [Security policy](SECURITY.md) — private vulnerability reporting and supported versions.
- [Security model](docs/SECURITY_MODEL.md) — current runtime, extension, secret, CI and release boundaries.
- [Wiki](https://github.com/aliasfoxkde/caffeine-cli/wiki) — usage and operations reference.
