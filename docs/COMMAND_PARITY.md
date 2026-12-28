# Python command parity inventory

`COMMAND_PARITY.json` is the snapshot of the 35 Python command names registered by the retained reference when loaded from an isolated `HOME` and `A0LITE_HOME` with default bundled-plugin settings. The count includes commands contributed by bundled plugins; aliases are recorded on their owning command and do not increase the count.

Each row records the reference description, options, source file and owner, current Rust mapping, migration disposition, and three contract fields: side effects, error behavior, and differential validation. `implemented` means the published native command covers the recorded contract. `partial` means a related Rust entry point exists but does not claim behavioral parity. `retired` means the behavior is intentionally dropped with a documented native replacement or safety rationale. `not_implemented` means there is no equivalent native command and no retirement decision yet.

Priority values are `P0` for agent/session/automation blockers, `P1` for settings and supporting operations, and `review` where the feature should be assessed for retirement or replacement before porting.

## Close a command

1. Read the source file named by the row and its nearest `AGENTS.md` contract.
2. Record concrete arguments, aliases, option values, state changes, output streams, exit codes, and errors in that row.
3. Decide whether the behavior serves AI operation, automation, safety, or maintainability. Port it, map it to an equivalent native operation, or document why it is retired. Record a retired row with its replacement or rationale in `porting_note`.
4. Add isolated Python/Rust process fixtures for supported behavior and countercases. Set `differential_validation` to the test path only after the fixture passes.
5. Set `rust_status` to `implemented` only when the published native command has matching observable behavior. Keep partial mappings explicit.

The matrix is a work queue, not a claim that all Python commands should be copied. Third-party plugin commands are not included; their trust and capability contract is in [`PLUGIN_CONTRACT.md`](../src/PLUGIN_CONTRACT.md).
