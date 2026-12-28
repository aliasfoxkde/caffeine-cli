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
            "title <id> [<text...>]",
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
        name: "compact",
        aliases: &[],
        arguments: &["<id> [what to keep]"],
        summary: "Summarize a stored chat to free context.",
        status: "implemented",
    },
    CommandInfo {
        name: "context",
        aliases: &[],
        arguments: &["[<compact at> <limit>] [--json]"],
        summary: "Show context use and limits, or save new token limits.",
        status: "implemented",
    },
    CommandInfo {
        name: "params",
        aliases: &[],
        arguments: &["[<path>=<value> ...]"],
        summary: "Show effective request parameters or persist parameter overrides.",
        status: "implemented",
    },
    CommandInfo {
        name: "reasoning",
        aliases: &["thinking", "effort"],
        arguments: &["[level]"],
        summary: "Show or set the reasoning level sent with model requests.",
        status: "implemented",
    },
    CommandInfo {
        name: "cwd",
        aliases: &[],
        arguments: &["[path]"],
        summary: "Show the working directory, or change it.",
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
        name: "trust",
        aliases: &[],
        arguments: &["[off]"],
        summary: "Trust this project's AGENTS.md, .a0lite, and skills, or take trust back.",
        status: "implemented",
    },
    CommandInfo {
        name: "init",
        aliases: &[],
        arguments: &["[shared]"],
        summary: "Create per-directory configuration folders.",
        status: "implemented",
    },
    CommandInfo {
        name: "cleanup",
        aliases: &[],
        arguments: &["[days]"],
        summary: "Delete old stored chats older than the selected number of days.",
        status: "implemented",
    },
    CommandInfo {
        name: "info",
        aliases: &[],
        arguments: &["[--json]"],
        summary: "Show version, working directory, config roots, trust, and plugins.",
        status: "implemented",
    },
    CommandInfo {
        name: "plugins",
        aliases: &[],
        arguments: &[
            "[list] [--json]",
            "on <author/repo>",
            "off <author/repo>",
            "inspect <path> [--json]",
        ],
        summary: "List or inspect plugins, or change discovery switches; execution stays disabled.",
        status: "implemented",
    },
    CommandInfo {
        name: "tips",
        aliases: &[],
        arguments: &[],
        summary: "List tips from trusted config roots and enabled plugins.",
        status: "implemented",
    },
    CommandInfo {
        name: "sessions",
        aliases: &[],
        arguments: &[],
        summary: "List chats that are currently open by a running process.",
        status: "implemented",
    },
    CommandInfo {
        name: "acp",
        aliases: &[],
        arguments: &[],
        summary: "Serve the Agent Client Protocol over stdio.",
        status: "implemented",
    },
    CommandInfo {
        name: "serve",
        aliases: &[],
        arguments: &["--port <port>", "--allow-tools"],
        summary: "Serve the authenticated loopback local API.",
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
        "commands": ["acp", "ask", "chat", "cleanup", "compact", "config", "context", "cwd", "help", "info", "init", "mcp", "model", "models", "params", "pipe", "plugins", "provider", "reasoning", "serve", "sessions", "status", "tips", "trust"],
        "capabilities": {
            "one_shot_chat": true,
            "interactive_chat": true,
            "tool_execution": true,
            "tool_execution_requires_explicit_cli_grant": true,
            "chat_history": true,
            "config_write": true,
            "cancellation": true,
            "session_routing": false,
            "api": true,
            "api_auth": true,
            "api_tools_require_explicit_server_grant": true,
            "mcp": true,
            "mcp_cancellation": true,
            "acp": true,
            "acp_cancellation": true,
            "plugin_execution": false,
            "process_handoff": false
        }
    })
}
