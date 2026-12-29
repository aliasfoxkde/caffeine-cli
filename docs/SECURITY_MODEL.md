# Security model

This document describes verified runtime boundaries and remaining security work. Passing a security scan alone does not establish release readiness.

## Shipped controls

- Provider settings are loaded into a process-local snapshot. Inherited environment variables override `.env` values. Values are not printed by `models`; provider errors redact configured keys and headers.
- Chat histories are bounded, stored separately under `CAFFEINE_HOME`, and protected by per-chat exclusive process locks; an active chat cannot be resumed or deleted concurrently. Saving rejects unmatched assistant tool calls.
- Isolated chat overrides are capped at 1 MiB and written as private `config.json` files inside the chat directory. Values are JSON configuration, not transcript messages, and are not emitted in events.
- `config show` and `config get` redact likely secret fields. `config set` and `config forget` write only the personal config layer, under an exclusive file lock, with a 1 MiB input/output cap, atomic replacement, and private Unix permissions. `config env set` reads at most 64 KiB from stdin, never from command arguments; `config env show|get` redact values and `forget` removes the selected variable. Writes are locked, atomic, and private.
- Native model discovery is read-only and limited to the configured OpenAI-compatible chat API. `ask` is stateless; `chat` persists bounded conversation messages under the separate native state home.
- Project config and instruction files are included only when the project trust snapshot allows them. Plugin manifests are parsed as bounded data; Rust does not execute plugins.
- The retained Python reference can execute terminal tools and Python extensions when invoked directly as `a0lite`; it is not launched by the Caffeine binary. Treat it as a fully capable local agent and only run it in workspaces and with credentials you trust.
- MCP and ACP run over local stdio and cannot grant terminal access. The local API binds only to `127.0.0.1`, uses a bearer token, caps requests at 1 MiB, applies 30-second socket timeouts, and serves at most 32 concurrent connection workers. Generated API tokens come from the operating system random source; startup fails if secure randomness is unavailable. API shell access requires `serve --allow-tools`.
- CI uses read-only contents permissions. Only the tagged release workflow writes draft release artifacts. Actions are pinned to commit hashes.
- GitHub private vulnerability reporting, Dependabot security updates, secret scanning, push protection and the `Safeguards` ruleset are enabled. CodeQL CI uses v4 and its first successful scan is pending. The repository-level immutable-release setting is disabled while the next draft is prepared. Existing releases remain individually immutable, so their legacy wrapper asset cannot be removed without deleting the whole release and retiring its tag; release notes now warn users about that setup-specific asset. The release workflow stages a draft with every target and checksum; re-enable release immutability before publishing it. Re-check repository settings when changing workflows or rules.

## Secret handling

Keep provider credentials in environment variables or ignored local `.env` files. Never put credentials, user prompts, hidden reasoning, raw benchmark runs, or provider responses in issues, logs, fixtures, or release artifacts. Use fake credentials in tests. If a credential is exposed, revoke it first, then report the exposure privately.

## Extensions and untrusted input

Rust plugin discovery does not install or run code. Future script and worker execution must remain disabled by default, bind approvals to immutable content hashes, separate approval from requested capabilities, and enforce OS-level isolation and resource limits. Declarative rules must not evaluate shell or arbitrary expressions.

Project instructions, skills, plugin manifests, tool output, and provider responses are untrusted data. They cannot override runtime policy or grant capabilities. Native terminal execution is disabled unless the caller explicitly invokes `ask --tools` or `chat --tools`; this grants model-selected shell commands the caller's OS permissions in the current working directory. Commands are bounded to 64 KiB input, 64 KiB stdout and stderr each, and 120 seconds, with process-tree termination on timeout or local cancellation (SIGTERM, then SIGKILL after a short grace period). These limits control resource use, not command authority: do not enable shell tools for untrusted prompts or providers. JSONL records tool start/result events; logs must not include credentials or hidden reasoning.

## Release and dependency controls

Cargo dependencies are locked. Review dependency alerts and CodeQL findings before releases. Build official artifacts from source-verified tags; verify checksums and GitHub attestations where available. Publish all intended platform assets before enabling release immutability.

## Known limits

- Chat create/resume/list/clear/export/title, trust/init/info/cleanup/plugins/tips/sessions, context/compact, interactive goal state, and persistent turns are implemented. Plugin discovery and Python conversion inspection are read-only and never execute plugin code. Local CLI cancellation stops stalled provider requests and running terminal tools, and saves matching interrupted tool results. MCP `notifications/cancelled` stops waiting for in-flight ask/model calls and suppresses their response; a detached blocking provider worker may remain until its request timeout. MCP now bounds active request workers to eight and rejects duplicate active request IDs. The local API binds only to `127.0.0.1`, requires a bearer token of at least 16 characters, enforces a 1 MiB request limit, 30-second connection timeouts, and 32 concurrent workers. Authenticated session and identified stateless-turn cancel routes request cancellation only for the matching active turn; idle IDs return `session_not_running` or `request_not_running`. Stateless IDs are bounded and path-safe, and duplicate active IDs are rejected. Duplicate active session turns return `session_busy` before reopening the persisted chat; cross-session simultaneous-turn integration remains unverified. ACP uses bounded JSON-RPC lines over local stdio, supports session cancellation, and caps active prompt workers at eight. Native plugin execution, external session routing, MCP authorization beyond the local stdio process boundary, and remote authentication remain disabled or incomplete. CLI terminal tool access is explicitly enabled per invocation and MCP/ACP cannot grant it.
- Config operations support JSON settings plus personal `.env` management; they do not reproduce every Python configuration command. Secret redaction is key-name based and should not be treated as a substitute for keeping secrets out of config output.
- The Linux binary dynamically links to glibc and libgcc. Windows and macOS release artifacts cross-compile, but this host has not run native target smoke tests for them.
- The published binary predates the current Rust behavior and is not signed with a separate project-controlled signing key.
- The separately invoked Python reference has a broader capability surface than the native runtime; this project does not sandbox it, and Caffeine never starts it.
