# Security model

This document describes verified runtime boundaries and remaining security work. Passing a security scan alone does not establish release readiness.

## Shipped controls

- Provider settings are loaded into a process-local snapshot. Inherited environment variables override `.env` values. Values are not printed by `models`; provider errors redact configured keys and headers.
- Chat histories are bounded, stored separately under `CAFFEINE_HOME`, and protected by per-chat exclusive process locks; an active chat cannot be resumed or deleted concurrently.
- Isolated chat overrides are capped at 1 MiB and written as private `config.json` files inside the chat directory. Values are JSON configuration, not transcript messages, and are not emitted in events.
- `config show` and `config get` redact likely secret fields. JSON `config set`/`forget` write only the personal config layer. `config env set <name> --stdin` writes personal `.env` values without placing them in process arguments; `env show`/`get` redact all values. Both use locked atomic writes, bounded files, and private Unix permissions.
- Native model discovery is read-only and limited to the configured OpenAI-compatible chat API. `ask` is stateless; `chat` persists bounded conversation messages under the separate native state home.
- Project config and instruction files are included only when the project trust snapshot allows them. Plugin manifests are parsed as bounded data; Rust does not execute plugins.
- The retained Python reference can execute terminal tools and Python extensions when invoked directly as `a0lite`; it is not launched by the Caffeine binary. Treat it as a fully capable local agent and only run it in workspaces and with credentials you trust.
- MCP is available only over stdio and exposes status, model listing, and ask without terminal access. No local API or ACP server is shipped; do not expose an unauthenticated service.
- CI uses read-only contents permissions. Only the tagged release workflow writes draft release artifacts. Actions are pinned to commit hashes.
- GitHub private vulnerability reporting, Dependabot security updates, secret scanning, push protection and the `Safeguards` ruleset are enabled. CodeQL CI uses v4 and its first successful scan is pending. The repository-level immutable-release setting is disabled while the next draft is prepared. Existing releases remain individually immutable, so their legacy wrapper asset cannot be removed without deleting the whole release and retiring its tag; release notes now warn users about that setup-specific asset. The release workflow stages a draft with every target and checksum; re-enable release immutability before publishing it. Re-check repository settings when changing workflows or rules.

## Secret handling

Keep provider credentials in environment variables or ignored local `.env` files. Never put credentials, user prompts, hidden reasoning, raw benchmark runs, or provider responses in issues, logs, fixtures, or release artifacts. Use fake credentials in tests. If a credential is exposed, revoke it first, then report the exposure privately.

## Extensions and untrusted input

Rust plugin discovery does not install or run code. Future script and worker execution must remain disabled by default, bind approvals to immutable content hashes, separate approval from requested capabilities, and enforce OS-level isolation and resource limits. Declarative rules must not evaluate shell or arbitrary expressions.

Project instructions, skills, plugin manifests, tool output, and provider responses are untrusted data. They cannot override runtime policy or grant capabilities. Native terminal execution is disabled unless the caller explicitly invokes `ask --tools` or `chat --tools`; this grants model-selected shell commands the caller's OS permissions in the current working directory. Commands are bounded to 64 KiB input, 64 KiB stdout and stderr each, and 120 seconds, with process-tree termination on timeout. These limits control resource use, not command authority: do not enable shell tools for untrusted prompts or providers. JSONL records tool start/result events; logs must not include credentials or hidden reasoning.

## Release and dependency controls

Cargo dependencies are locked. Review dependency alerts and CodeQL findings before releases. Build official artifacts from source-verified tags; verify checksums and GitHub attestations where available. Publish all intended platform assets before enabling release immutability.

## Known limits

- Chat create/resume/list/clear/export and persistent turns are implemented. CLI ask/chat Ctrl-C interrupts provider I/O and terminates an active granted terminal process tree; MCP request cancellation, graceful shutdown, native plugin execution, local API/ACP, MCP authorization beyond the local stdio process boundary, and remote authentication are incomplete. CLI terminal tool access is explicitly enabled per invocation and MCP cannot grant it.
- Config supports JSON settings and bounded personal `.env` management; full Python configuration/dialog parity remains incomplete. JSON redaction is key-name based, while `.env` output always redacts values. Do not treat either as a substitute for keeping secrets out of logs and fixtures.
- The Linux binary dynamically links to glibc and libgcc. Other platforms have not been validated yet.
- The published binary predates the current Rust behavior and is not signed with a separate project-controlled signing key.
- The separately invoked Python reference has a broader capability surface than the native runtime; this project does not sandbox it, and Caffeine never starts it.
