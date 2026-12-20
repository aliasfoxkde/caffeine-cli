use serde_json::Value;

struct CommandInfo {
    name: &'static str,
    aliases: &'static [&'static str],
    arguments: &'static [&'static str],
    summary: &'static str,
    status: &'static str,
}

const COMMANDS: &[CommandInfo] = &[
    CommandInfo {
        name: "help",
        aliases: &["?"],
        arguments: &["--json"],
        summary: "Show the supported command surface.",
        status: "implemented",
    },
    CommandInfo {
        name: "ask",
        aliases: &[],
        arguments: &["--tools", "--jsonl", "<text...>"],
        summary: "Send a prompt through the configured model; local shell access requires --tools.",
        status: "implemented",
    },
    CommandInfo {
        name: "chat",
        aliases: &["new"],
        arguments: &[
            "new [--tools] [--jsonl]",
            "list [--json]",
            "resume <id> [--tools] [--jsonl]",
            "clear <id>",
            "export <id> [--jsonl]",
        ],
        summary: "Create, resume, list, clear, or export a persistent chat.",
        status: "implemented",
    },
    CommandInfo {
        name: "config",
        aliases: &[],
        arguments: &[
            "show",
            "get <json-pointer>",
            "set <json-pointer> <json-value>",
            "forget <json-pointer>",
            "env show|get <name>|set <name> --stdin|forget <name>",
        ],
        summary: "Inspect redacted settings or atomically update a personal config layer.",
        status: "implemented",
    },
    CommandInfo {
        name: "models",
        aliases: &[],
        arguments: &["--json"],
        summary: "List models from the configured OpenAI-compatible provider.",
        status: "implemented",
    },
    CommandInfo {
        name: "model",
        aliases: &[],
        arguments: &["[id]"],
        summary: "Show or select a model ID for the configured provider.",
        status: "implemented",
    },
    CommandInfo {
        name: "provider",
        aliases: &[],
        arguments: &["[name]"],
        summary: "Show or select a configured provider; changing providers clears the model.",
        status: "implemented",
    },
    CommandInfo {
        name: "mcp",
        aliases: &[],
        arguments: &[],
        summary: "Serve the Caffeine tool interface over MCP stdio.",
        status: "implemented",
    },
    CommandInfo {
        name: "pipe",
        aliases: &[],
        arguments: &["--check"],
        summary: "Report the pipe protocol version without starting a session.",
        status: "implemented",
    },
    CommandInfo {
        name: "status",
        aliases: &[],
        arguments: &["--json"],
        summary: "Report implemented and unavailable native capabilities.",
        status: "implemented",
    },
];

struct OptionInfo {
    name: &'static str,
    behavior: &'static str,
}

const LAUNCH_OPTIONS: &[OptionInfo] = &[
    OptionInfo {
        name: "--version",
        behavior: "Print the executable version.",
    },
    OptionInfo {
        name: "--config=<json-object>",
        behavior: "Load process-local overrides for ask, models, or chat; chat-local saved overrides take lower precedence.",
    },
    OptionInfo {
        name: "--isolated",
        behavior: "Create a private per-chat config layer that is applied again when the chat resumes.",
    },
    OptionInfo {
        name: "--session=<id>",
        behavior: "Rejected with an explicit error; session routing is not implemented.",
    },
];

pub fn render(json: bool) -> Result<String, serde_json::Error> {
    if json {
        let commands = COMMANDS
            .iter()
            .map(|command| {
                serde_json::json!({
                    "name": command.name,
                    "aliases": command.aliases,
                    "arguments": command.arguments,
                    "summary": command.summary,
                    "status": command.status,
                })
            })
            .collect::<Vec<_>>();
        let launch_options = LAUNCH_OPTIONS
            .iter()
            .map(|option| {
                serde_json::json!({
                    "name": option.name,
                    "behavior": option.behavior,
                })
            })
            .collect::<Vec<_>>();
        return serde_json::to_string(&serde_json::json!({
            "name": "caffeine",
            "version": env!("CARGO_PKG_VERSION"),
            "status": "ready",
            "commands": commands,
            "launch_options": launch_options,
        }));
    }

    let mut lines = vec![
        format!("caffeine {}", env!("CARGO_PKG_VERSION")),
        "Commands:".to_owned(),
    ];
    for command in COMMANDS {
        let arguments = if command.arguments.is_empty() {
            String::new()
        } else {
            format!(" {}", command.arguments.join(" "))
        };
        let aliases = if command.aliases.is_empty() {
            String::new()
        } else {
            format!(" (aliases: {})", command.aliases.join(", "))
        };
        lines.push(format!(
            "  {}{arguments}{aliases}  {}",
            command.name, command.summary
        ));
    }
    lines.push("Launch options:".to_owned());
    for option in LAUNCH_OPTIONS {
        lines.push(format!("  {}  {}", option.name, option.behavior));
    }
    Ok(lines.join("\n"))
}
pub fn status_value() -> Value {
    serde_json::json!({
        "runtime": "caffeine",
        "version": env!("CARGO_PKG_VERSION"),
        "runtime_status": "ready",
        "commands": ["ask", "chat", "config", "help", "mcp", "model", "models", "provider", "pipe", "status"],
        "capabilities": {
            "one_shot_chat": true,
            "interactive_chat": true,
            "tool_execution": true,
            "tool_execution_requires_explicit_cli_grant": true,
            "chat_history": true,
            "config_write": true,
            "session_routing": false,
            "api": false,
            "mcp": true,
            "acp": false,
            "plugin_execution": false,
            "process_handoff": false
        }
    })
}
