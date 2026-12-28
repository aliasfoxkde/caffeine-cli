# Caffeine-cli — agent entrypoint

This is the project-wide work contract. Before editing, read this file and every nearer `AGENTS.md` covering the target path. The Python source under `a0lite/` is a retained reference; Caffeine-cli is the Rust product.

## Core DOX

`AGENTS.md` files are binding. Keep source, docs, tests and durable decisions understandable from this file plus the nearest child contract.

### Before editing

1. Confirm branch, worktree status and exact task scope. Preserve all user changes.
2. Identify target files and read every `AGENTS.md` between root and target.
3. Read the owning source contract and tests; use graph discovery only when the graph route is selected and available.
4. Check `docs/README.md`, `docs/AI_WORKFLOW.md`, `docs/CONVENTIONS.md` and `docs/QUALITY_PLAN.md`.
5. For upstream A0 Lite changes, read `docs/UPSTREAM_AUDIT.md`; never merge upstream wholesale or add a persistent upstream remote.

### After editing

1. Run the existing relevant verification; Rust builds/tests use the managed Harness profiles.
2. Re-check changed paths against this DOX chain. Update the closest owning contract and affected parent/child indexes when behavior, ownership, boundaries or workflow changes.
3. Check docs, errors, generated outputs, secrets and the full diff. Report verified facts separately from remaining work.

Keep docs short and operational. Delete stale claims instead of explaining history. Do not add tests unless the task asks for verification or a code contract requires them. Do not commit unless the user has authorized it.

## Global harness and infrastructure

The canonical user-wide harness is `/home/mkinney/repos/backend-fixed`; apply universal quality and safety rules while this repository owns project policy. Do not require symlinks to its `CLAUDE.md` or `.claude` folders.

When creating or onboarding a repository, read `/home/mkinney/repos/backend-fixed/.claude/rules/scaffolding.md`. Verify supported GitHub settings and the `Safeguards` ruleset through the host API/UI; record unsupported controls without claiming success.

Base sessions load no MCP tools. Choose only the narrowest category using `codex-profile <category>` or `CLAUDE_MCP_PROFILE=<category> claude-yolo`; default is `none`. Use `codex-profile list` to inspect membership. Do not inspect a server's tool schema before selecting it.

Keep tool-call arguments below 4,096 tokens; use smaller chunks for file content. Do not repeat truncated/unsafe calls unchanged. Managed build/test/lint work goes through backend-fixed; do not bypass its resource lease with direct Cargo builds.

## Project

Caffeine-cli is an AI-first agent runtime paired with optional Amortyx, OpenCodifier and `llm.asm` services. The runtime should have one typed request/event core behind CLI, API, MCP, ACP and GUI clients. AI/automation paths use compact bounded data; human rendering is optional.

The GitHub repository is `aliasfoxkde/caffeine-cli`, detached from the original fork network. The local `upstream` remote has been removed. Audit the original A0 Lite source through the process in `docs/UPSTREAM_AUDIT.md`; do not reconnect or merge it wholesale.

## Binding principles

1. Minimal first. Every line, dependency and concept earns its place.
2. Lock dependencies. Measure their binary size, memory and runtime linkage. Optional model and stack integrations stay optional.
3. Keep the kernel small. Runtime modules own complete concepts; protocol frontends adapt, they do not implement a second agent.
4. Make extension points explicit and typed. Load enabled extensions once at startup; changes take effect on restart.
5. Keep settings process-local and snapshot-based. Never let one process silently mutate another process's live settings.
6. Deny capabilities by default. Trust, plugin enablement and capability approval are distinct decisions.
7. Keep AI requests, events and logs structured, bounded and redacted. Never log secrets or hidden reasoning by default.
8. Preserve the Python behavioral reference until each supported Rust path passes differential tests. Translate useful upstream fixes; drop optional features only with a documented AI-value/safety rationale.
9. Optimize by evidence. Target 10x on measurable local dispatch/routing/serialization paths; do not claim zero latency or conflate inference wait with runtime overhead.
10. Keep platform claims honest. Desktop/server may own a local terminal after tests; mobile and browser clients use the authenticated service and expose reduced capabilities.
11. Keep Cargo SemVer as three numeric parts. Git release tags use `v<semver>.<commit-hash>` and carry concise notes, checksums and provenance.
12. Docs are the contract. Each durable behavior has an owning doc and verification pointer.

## Architecture and source map

| Path | Ownership |
|---|---|
| `src/` | Caffeine-cli Rust runtime. `src/AGENTS.md` is the local contract. |
| `a0lite/` | A0 Lite Python reference and its legacy contracts. See `a0lite/core/AGENTS.md`, `a0lite/extensions/AGENTS.md` and `a0lite/plugins/AGENTS.md`. |
| `tests/` | Python reference tests, Rust parity tests and opt-in benchmarks. See `tests/AGENTS.md`. |
| `docs/` | Structure, conventions, agent workflow, quality gates and upstream audit. See `docs/AGENTS.md`. |
| `.github/workflows/` | CI, security scanning, and cross-platform releases. See `.github/AGENTS.md`. |
| `SECURITY.md`, `docs/SECURITY_MODEL.md` | Vulnerability intake and shipped security boundaries. |
| `.a0lite/` | Repo-backed settings for the Python behavioral reference. See `.a0lite/AGENTS.md`. |
| `bin/` | Thin Python-reference and native launch wrappers. See `bin/AGENTS.md`. |
| `Cargo.toml`, `Cargo.lock` | Rust package, `caffeine` executable, dependency lock and release profile. |

Do not extend the Python architecture as the Caffeine runtime. Port its observable behavior into Rust modules; keep the source available as a test oracle.

## Development and verification

```sh
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit a0lite-rust-fmt --cwd "$PWD" --timeout 3600
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit a0lite-rust-tests --cwd "$PWD" --timeout 3600
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit a0lite-rust-clippy --cwd "$PWD" --timeout 3600
python3 /home/mkinney/repos/backend-fixed/scripts/harness_job_manager.py submit cargo-build-release --cwd "$PWD" --timeout 3600
uv run python -m unittest discover -t . tests
```

Wait for each returned job ID with the Harness `wait JOB_ID --timeout 60` command. Rust formatting checks, tests, Clippy and release builds must go through these managed profiles; use `host-build-lease -- cargo fmt --all` only to apply formatting. Keep test homes and provider fixtures isolated; never point development at the installed A0 Lite state.

Native Rust supports version/help/status, provider and model selection, JSON config and stdin-only personal `.env` writes, context/parameter/reasoning controls, persistent chats and chat management, operational commands, stateless `ask`, MCP stdio, an authenticated loopback API (`serve`), ACP stdio, and `pipe --check`. Shell access requires an explicit CLI `--tools` grant; API shell access requires server startup with `--allow-tools`. MCP and ACP cannot grant shell access. CLI, MCP, API, and ACP use native runtime services without a Python handoff. The Python command inventory has 35 entries: 22 native mappings and 13 documented retirements; exact output/error/side-effect differential coverage remains open. External session routing, executable plugins, OpenCodifier decision routing, full production hardening, and task-level parity/performance evidence remain incomplete. See `docs/EXECUTION_PLAN.md` and `docs/QUALITY_PLAN.md` for exact status.

## Child DOX index

| Child | Scope |
|---|---|
| [`src/AGENTS.md`](src/AGENTS.md) | Rust modules, security boundaries and parity workflow. |
| [`a0lite/core/AGENTS.md`](a0lite/core/AGENTS.md) | Python reference kernel, config roots, trust and plugin loading. |
| [`a0lite/extensions/AGENTS.md`](a0lite/extensions/AGENTS.md) | Python reference extension behavior and interfaces. |
| [`a0lite/plugins/AGENTS.md`](a0lite/plugins/AGENTS.md) | Python reference plugin contract. |
| [`tests/AGENTS.md`](tests/AGENTS.md) | Contract fixtures and benchmarks. |
| [`docs/AGENTS.md`](docs/AGENTS.md) | Project docs, quality plan and source audit. |
| [`.github/AGENTS.md`](.github/AGENTS.md) | GitHub Actions and release workflows. |
| [`.a0lite/AGENTS.md`](.a0lite/AGENTS.md) | Repo-backed Python settings and legacy Amortyx launcher. |
| [`bin/AGENTS.md`](bin/AGENTS.md) | Python and native launch wrappers. |

Root-owned files: `README.md`, `SECURITY.md`, `CONTRIBUTING.md`, `Cargo.toml`, `Cargo.lock`, `pyproject.toml`, `uv.lock`, legacy Python-reference `install.sh`/`release.json`, and `LICENSE`.
