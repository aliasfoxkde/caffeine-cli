use caffeine_cli::provider::FailureKind;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

#[derive(Clone, Copy)]
enum ErrorOutput {
    Human,
    Json,
    JsonLines,
}

fn fail(code: &str, message: &str, retryable: bool, output: ErrorOutput, status: u8) -> ExitCode {
    match output {
        ErrorOutput::Human => eprintln!("Error[{code}]: {message}"),
        ErrorOutput::Json => println!(
            "{}",
            serde_json::json!({"error":{"code":code,"message":message,"retryable":retryable}})
        ),
        ErrorOutput::JsonLines => println!(
            "{}",
            serde_json::json!({"type":"error","code":code,"message":message,"retryable":retryable})
        ),
    }
    ExitCode::from(status)
}

fn provider_error_fields(kind: FailureKind) -> (&'static str, bool) {
    match kind {
        FailureKind::Retryable => ("provider_retryable", true),
        FailureKind::Cancelled => ("cancelled", false),
        FailureKind::Permanent => ("provider_error", false),
    }
}

fn provider_failure(error: caffeine_cli::provider::ProviderError, output: ErrorOutput) -> ExitCode {
    let (code, retryable) = provider_error_fields(error.kind);
    fail(
        code,
        &error.message,
        retryable,
        output,
        if error.kind == FailureKind::Cancelled {
            130
        } else {
            1
        },
    )
}

fn missing_credential<'a>(
    provider: &'a caffeine_cli::provider::Provider,
    snapshot: &caffeine_cli::config::Snapshot,
) -> Option<&'a str> {
    provider
        .key
        .strip_prefix('$')
        .filter(|name| snapshot.environment.get(*name).is_none_or(String::is_empty))
}

fn status(json: bool) -> ExitCode {
    let value = caffeine_cli::commands::status_value();
    if json {
        println!("{value}");
    } else {
        println!("Caffeine runtime: ready");
        println!(
            "Native commands: acp, ask, chat, cleanup, compact, config, context, cwd, help, info, init, mcp, model, models, params, pipe, plugins, provider, reasoning, serve, sessions, status, tips, trust"
        );
        println!(
            "Shell tools require an explicit `--tools` grant. ACP is available over stdio; the local API requires a bearer token. Plugin execution and session routing are unavailable."
        );
    }
    ExitCode::SUCCESS
}

fn redact_config(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                let normalized = key.to_ascii_lowercase().replace('-', "_");
                if matches!(
                    normalized.as_str(),
                    "key" | "token" | "password" | "secret" | "authorization"
                ) || normalized.contains("key")
                    || normalized.contains("token")
                    || normalized.contains("secret")
                    || normalized.contains("password")
                    || normalized.contains("credential")
                    || normalized.contains("auth")
                {
                    *value = serde_json::Value::String("[redacted]".to_owned());
                } else {
                    redact_config(value);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                redact_config(item);
            }
        }
        _ => {}
    }
}

fn config_command(args: &[String]) -> Option<ExitCode> {
    if args.first().map(String::as_str) != Some("config") {
        return None;
    }
    if args.get(1).map(String::as_str) == Some("env") {
        return Some(config_env_command(&args[2..]));
    }
    let output = ErrorOutput::Json;
    let Some(action) = args.get(1).map(String::as_str) else {
        return Some(fail(
            "invalid_arguments",
            "usage: caffeine config show | get <json-pointer> | set <json-pointer> <json-value> | forget <json-pointer>",
            false,
            output,
            2,
        ));
    };
    match action {
        "show" if args.len() == 2 => {
            let snapshot = match load_base_snapshot() {
                Ok(snapshot) => snapshot,
                Err(error) => return Some(fail("config_error", &error, false, output, 1)),
            };
            let mut settings = serde_json::Value::Object(snapshot.settings);
            redact_config(&mut settings);
            println!("{}", serde_json::json!({"settings":settings}));
            Some(ExitCode::SUCCESS)
        }
        "get" if args.len() == 3 => {
            let snapshot = match load_base_snapshot() {
                Ok(snapshot) => snapshot,
                Err(error) => return Some(fail("config_error", &error, false, output, 1)),
            };
            let mut settings = serde_json::Value::Object(snapshot.settings);
            redact_config(&mut settings);
            let settings = settings.as_object().expect("config snapshot is an object");
            let value = match caffeine_cli::config::get_value(settings, &args[2]) {
                Ok(Some(value)) => {
                    serde_json::json!({"found":true,"value":value})
                }
                Ok(None) => serde_json::json!({"found":false}),
                Err(error) => return Some(fail("invalid_config_path", &error, false, output, 2)),
            };
            println!("{value}");
            Some(ExitCode::SUCCESS)
        }
        "set" if args.len() == 4 => {
            let value: serde_json::Value = match serde_json::from_str(&args[3]) {
                Ok(value) => value,
                Err(error) => {
                    return Some(fail(
                        "invalid_config_value",
                        &error.to_string(),
                        false,
                        output,
                        2,
                    ));
                }
            };
            let root = match config_write_root() {
                Ok(root) => root,
                Err(error) => return Some(fail("config_error", &error, false, output, 1)),
            };
            if let Err(error) = caffeine_cli::config::set_value(&root, &args[2], value) {
                return Some(fail("config_write_error", &error, false, output, 1));
            }
            println!("{}", serde_json::json!({"ok":true,"path":args[2]}));
            Some(ExitCode::SUCCESS)
        }
        "forget" if args.len() == 3 => {
            let root = match config_write_root() {
                Ok(root) => root,
                Err(error) => return Some(fail("config_error", &error, false, output, 1)),
            };
            let removed = match caffeine_cli::config::forget_value(&root, &args[2]) {
                Ok(removed) => removed,
                Err(error) => return Some(fail("config_write_error", &error, false, output, 1)),
            };
            println!(
                "{}",
                serde_json::json!({"ok":true,"removed":removed,"path":args[2]})
            );
            Some(ExitCode::SUCCESS)
        }
        _ => Some(fail(
            "invalid_arguments",
            "usage: caffeine config show | get <json-pointer> | set <json-pointer> <json-value> | forget <json-pointer>",
            false,
            output,
            2,
        )),
    }
}

fn config_env_command(args: &[String]) -> ExitCode {
    let output = ErrorOutput::Json;
    let Some(action) = args.first().map(String::as_str) else {
        return fail(
            "invalid_arguments",
            "usage: caffeine config env show | get <name> | set <name> --stdin | forget <name>",
            false,
            output,
            2,
        );
    };
    let root = match config_write_root() {
        Ok(root) => root,
        Err(error) => return fail("config_error", &error, false, output, 1),
    };
    match action {
        "show" if args.len() == 1 => {
            let values = match caffeine_cli::config::read_env(&root) {
                Ok(values) => values,
                Err(error) => return fail("config_read_error", &error, false, output, 1),
            };
            let redacted = values
                .keys()
                .map(|name| {
                    (
                        name.clone(),
                        serde_json::Value::String("[redacted]".to_owned()),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            println!("{}", serde_json::json!({"environment":redacted}));
            ExitCode::SUCCESS
        }
        "get" if args.len() == 2 => {
            let values = match caffeine_cli::config::read_env(&root) {
                Ok(values) => values,
                Err(error) => return fail("config_read_error", &error, false, output, 1),
            };
            let result = if values.contains_key(&args[1]) {
                serde_json::json!({"found":true,"value":"[redacted]"})
            } else {
                serde_json::json!({"found":false})
            };
            println!("{result}");
            ExitCode::SUCCESS
        }
        "set" if args.len() == 3 && args[2] == "--stdin" => {
            let value = match read_secret_stdin() {
                Ok(value) => value,
                Err(error) => return fail("invalid_environment_value", &error, false, output, 2),
            };
            if let Err(error) = caffeine_cli::config::set_env_value(&root, &args[1], &value) {
                return fail("environment_write_error", &error, false, output, 1);
            }
            println!("{}", serde_json::json!({"ok":true,"name":args[1]}));
            ExitCode::SUCCESS
        }
        "forget" if args.len() == 2 => {
            let removed = match caffeine_cli::config::forget_env_value(&root, &args[1]) {
                Ok(removed) => removed,
                Err(error) => return fail("environment_write_error", &error, false, output, 1),
            };
            println!(
                "{}",
                serde_json::json!({"ok":true,"removed":removed,"name":args[1]})
            );
            ExitCode::SUCCESS
        }
        _ => fail(
            "invalid_arguments",
            "usage: caffeine config env show | get <name> | set <name> --stdin | forget <name>",
            false,
            output,
            2,
        ),
    }
}

fn read_secret_stdin() -> Result<String, String> {
    let stdin = io::stdin();
    let mut input = stdin.lock().take(64 * 1024 + 3);
    let mut bytes = Vec::with_capacity(1024);
    input
        .read_to_end(&mut bytes)
        .map_err(|error| format!("could not read secret input: {error}"))?;
    if bytes.len() > 64 * 1024 + 2 {
        return Err("secret input exceeds the 64 KiB limit".to_owned());
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    if bytes.len() > 64 * 1024 {
        return Err("secret input exceeds the 64 KiB limit".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "secret input must be valid UTF-8".to_owned())
}

fn ops_command(args: &[String]) -> Option<ExitCode> {
    let command = args.first()?.as_str();
    if !matches!(
        command,
        "trust" | "init" | "cleanup" | "tips" | "sessions" | "info" | "plugins"
    ) {
        return None;
    }
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            return Some(fail(
                "runtime_error",
                &error.to_string(),
                false,
                ErrorOutput::Human,
                1,
            ));
        }
    };
    let paths =
        match caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root()) {
            Ok(paths) => paths,
            Err(error) => return Some(fail("config_error", &error, false, ErrorOutput::Human, 1)),
        };
    let tail = &args[1..];
    let result = match command {
        "trust" => {
            if tail.len() > 1 || tail.first().is_some_and(|value| value != "off") {
                Err("usage: caffeine trust [off]".to_owned())
            } else {
                caffeine_cli::ops::trust(
                    &paths,
                    &cwd,
                    tail.first().is_some_and(|value| value == "off"),
                )
            }
        }
        "init" => caffeine_cli::ops::init(&paths, &cwd, tail),
        "cleanup" => caffeine_cli::ops::cleanup(&paths, tail),
        "sessions" => {
            if tail.is_empty() {
                caffeine_cli::ops::sessions(&paths)
            } else {
                Err("usage: caffeine sessions".to_owned())
            }
        }
        "tips" => {
            if !tail.is_empty() {
                Err("usage: caffeine tips".to_owned())
            } else {
                match load_base_snapshot() {
                    Ok(snapshot) => caffeine_cli::ops::tips(&paths, &cwd, &snapshot),
                    Err(error) => Err(error),
                }
            }
        }
        "info" => {
            if tail.len() > 1 || tail.first().is_some_and(|value| value != "--json") {
                Err("usage: caffeine info [--json]".to_owned())
            } else {
                match load_base_snapshot() {
                    Ok(snapshot) => caffeine_cli::ops::info(
                        &paths,
                        &cwd,
                        &snapshot,
                        tail.first().is_some_and(|value| value == "--json"),
                    ),
                    Err(error) => Err(error),
                }
            }
        }
        "plugins" => match load_base_snapshot() {
            Ok(snapshot) => caffeine_cli::ops::plugins(&paths, &cwd, &snapshot, tail),
            Err(error) => Err(error),
        },
        _ => return None,
    };
    match result {
        Ok(output) => {
            println!("{output}");
            Some(ExitCode::SUCCESS)
        }
        Err(error) => Some(fail("command_error", &error, false, ErrorOutput::Human, 1)),
    }
}

fn context_command(args: &[String]) -> Option<ExitCode> {
    let command = args.first()?.as_str();
    if !matches!(command, "context" | "compact") {
        return None;
    }
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            return Some(fail(
                "runtime_error",
                &error.to_string(),
                false,
                ErrorOutput::Human,
                1,
            ));
        }
    };
    let paths =
        match caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root()) {
            Ok(paths) => paths,
            Err(error) => return Some(fail("config_error", &error, false, ErrorOutput::Human, 1)),
        };
    if command == "context" {
        let output = ErrorOutput::Human;
        let snapshot = match load_base_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => return Some(fail("config_error", &error, false, output, 1)),
        };
        let tail = &args[1..];
        let json = tail.len() == 1 && tail[0] == "--json";
        let counts = if json { &[][..] } else { tail };
        let updates = match caffeine_cli::context::prepare_limits(&snapshot, counts) {
            Ok(updates) => updates,
            Err(message) => return Some(fail("invalid_arguments", &message, false, output, 2)),
        };
        if counts.is_empty() && !json && !tail.is_empty() {
            return Some(fail(
                "invalid_arguments",
                "usage: caffeine context [<compact at> <limit>] [--json]",
                false,
                output,
                2,
            ));
        }
        let mut snapshot = snapshot;
        if let Some(updates) = updates {
            let root = match config_write_root() {
                Ok(root) => root,
                Err(error) => return Some(fail("config_error", &error, false, output, 1)),
            };
            if let Err(error) = caffeine_cli::config::set_values(&root, &updates) {
                return Some(fail("config_write_error", &error, false, output, 1));
            }
            caffeine_cli::config::merge(&mut snapshot.settings, &updates);
        }
        let prompt = match load_base_snapshot() {
            Ok(base) => caffeine_cli::agent::system_prompt(&base, &cwd).unwrap_or_default(),
            Err(_) => String::new(),
        };
        let messages: Vec<serde_json::Value> = Vec::new();
        if json {
            println!(
                "{}",
                caffeine_cli::context::report_json(&snapshot, &prompt, &messages)
            );
        } else {
            println!(
                "{}",
                caffeine_cli::context::report(&snapshot, &prompt, &messages)
            );
        }
        return Some(ExitCode::SUCCESS);
    }
    let output = ErrorOutput::Human;
    let Some(id) = args.get(1) else {
        return Some(fail(
            "invalid_arguments",
            "usage: caffeine compact <id> [what to keep]",
            false,
            output,
            2,
        ));
    };
    let mut chat = match caffeine_cli::chat_store::Chat::open(&paths.state_home, id) {
        Ok(chat) => chat,
        Err(error) => return Some(fail("chat_open_error", &error, false, output, 1)),
    };
    let mut snapshot = match load_base_snapshot() {
        Ok(snapshot) => snapshot,
        Err(error) => return Some(fail("config_error", &error, false, output, 1)),
    };
    caffeine_cli::config::merge(&mut snapshot.settings, &chat.settings);
    let runtime = match caffeine_cli::runtime::Runtime::from_snapshot(snapshot, &cwd) {
        Ok(runtime) => runtime,
        Err(error) => return Some(fail(error.code, &error.message, error.retryable, output, 1)),
    };
    let instructions = args[2..].join(" ");
    match caffeine_cli::context::compact(
        &runtime,
        &mut chat.messages,
        &instructions,
        &paths.install_root,
    ) {
        Ok(message) => {
            if let Err(error) = chat.save() {
                return Some(fail("chat_save_error", &error, false, output, 1));
            }
            println!("{message}");
            Some(ExitCode::SUCCESS)
        }
        Err(error) => Some(fail(error.code, &error.message, error.retryable, output, 1)),
    }
}

fn config_write_root() -> Result<std::path::PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let paths = caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root())?;
    caffeine_cli::config::personal_write_root(&paths, &cwd, &paths.trust_answers())
}

fn selection_command(args: &[String]) -> Option<ExitCode> {
    let snapshot = match load_base_snapshot() {
        Ok(snapshot) => snapshot,
        Err(error) => return Some(fail("config_error", &error, false, ErrorOutput::Human, 1)),
    };
    let prepared = match caffeine_cli::selection::prepare(&snapshot.settings, args) {
        Ok(Some(prepared)) => prepared,
        Ok(None) => return None,
        Err(caffeine_cli::selection::SelectionError::InvalidArguments(message)) => {
            return Some(fail(
                "invalid_arguments",
                message,
                false,
                ErrorOutput::Human,
                2,
            ));
        }
        Err(caffeine_cli::selection::SelectionError::EmptySelection) => {
            return Some(fail(
                "invalid_arguments",
                "selection must not be empty",
                false,
                ErrorOutput::Human,
                2,
            ));
        }
        Err(caffeine_cli::selection::SelectionError::ProviderNotSelected) => {
            return Some(fail(
                "provider_not_selected",
                "No provider is set. Choose one with: provider <name>",
                false,
                ErrorOutput::Human,
                1,
            ));
        }
        Err(caffeine_cli::selection::SelectionError::UnknownProvider(name)) => {
            return Some(fail(
                "unknown_provider",
                &format!("Unknown provider: {name}"),
                false,
                ErrorOutput::Human,
                1,
            ));
        }
        Err(caffeine_cli::selection::SelectionError::ProviderConfiguration(error)) => {
            return Some(fail(
                "provider_config_error",
                &error,
                false,
                ErrorOutput::Human,
                1,
            ));
        }
    };
    if let Some(updates) = prepared.updates {
        let root = match config_write_root() {
            Ok(root) => root,
            Err(error) => return Some(fail("config_error", &error, false, ErrorOutput::Human, 1)),
        };
        if let Err(error) = caffeine_cli::config::set_values(&root, &updates) {
            return Some(fail(
                "config_write_error",
                &error,
                false,
                ErrorOutput::Human,
                1,
            ));
        }
    }
    println!("{}", prepared.output);
    Some(ExitCode::SUCCESS)
}

enum ChatCommand {
    Respond(String),
    Next,
    Done,
}

fn emit_chat_error(jsonl: bool, code: &str, message: &str) {
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"error","code":code,"message":message,"retryable":false})
        );
    } else {
        eprintln!("Error: {message}");
    }
}

fn emit_chat_output(jsonl: bool, command: &str, output: &str) {
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"command_output","command":command,"output":output})
        );
    } else {
        println!("{output}");
    }
}

fn save_config_updates(updates: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let root = config_write_root()?;
    caffeine_cli::config::set_values(&root, updates)
}

fn selection_error(error: caffeine_cli::selection::SelectionError) -> (&'static str, String, u8) {
    use caffeine_cli::selection::SelectionError;
    match error {
        SelectionError::InvalidArguments(message) => ("invalid_arguments", message.to_owned(), 2),
        SelectionError::EmptySelection => (
            "invalid_arguments",
            "selection must not be empty".to_owned(),
            2,
        ),
        SelectionError::ProviderNotSelected => (
            "provider_not_selected",
            "No provider is set. Choose one with: provider <name>".to_owned(),
            1,
        ),
        SelectionError::UnknownProvider(name) => {
            ("unknown_provider", format!("Unknown provider: {name}"), 1)
        }
        SelectionError::ProviderConfiguration(error) => ("provider_config_error", error, 1),
    }
}

fn goal_prompt(text: &str) -> String {
    let path = caffeine_cli::paths::install_root().join("plugins/a0lite/goal/prompts/goal.md");
    let template = std::fs::read_to_string(path).unwrap_or_else(|_| {
        "Go on working toward this goal. It is the user's objective: keep all of it, and do not shrink it to what is easy or fits this turn.\n\n<goal>\n{goal}\n</goal>".to_owned()
    });
    template.replace("{goal}", text)
}

fn describe_goal(goal: Option<(String, String)>) -> String {
    match goal {
        Some((text, state)) => format!("Goal {state}: {text}"),
        None => "No goal".to_owned(),
    }
}

struct ChatCommandContext<'a> {
    session: &'a mut caffeine_cli::chat_store::Chat,
    snapshot: &'a mut caffeine_cli::config::Snapshot,
    provider: &'a mut caffeine_cli::provider::Provider,
    model: &'a mut String,
    cwd: &'a mut std::path::PathBuf,
    prompt: &'a mut String,
}

fn chat_command(text: &str, context: &mut ChatCommandContext<'_>, jsonl: bool) -> ChatCommand {
    let session = &mut *context.session;
    let snapshot = &mut *context.snapshot;
    let provider = &mut *context.provider;
    let model = &mut *context.model;
    let cwd = &mut *context.cwd;
    let prompt = &mut *context.prompt;
    let Some(rest) = text.strip_prefix('/') else {
        return ChatCommand::Respond(text.to_owned());
    };
    let (command, args) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(command, args)| (command, args.trim()));
    let args_vec: Vec<String> = if args.is_empty() {
        Vec::new()
    } else {
        vec![args.to_owned()]
    };
    match command {
        "exit" | "quit" => return ChatCommand::Done,
        "help" => match caffeine_cli::commands::render(false) {
            Ok(output) => emit_chat_output(jsonl, "/help", &output),
            Err(error) => emit_chat_error(jsonl, "runtime_error", &error.to_string()),
        },
        "continue" => {
            if session.messages.is_empty() {
                emit_chat_error(
                    jsonl,
                    "command_error",
                    "There is no conversation to go on with",
                );
            } else {
                return ChatCommand::Respond(String::new());
            }
        }
        "params" => match caffeine_cli::params::prepare_params(&snapshot.settings, &args_vec) {
            Ok(prepared) => {
                if let Some(updates) = prepared.updates {
                    if let Err(error) = save_config_updates(&updates) {
                        emit_chat_error(jsonl, "config_write_error", &error);
                    } else {
                        caffeine_cli::config::merge(&mut snapshot.settings, &updates);
                        emit_chat_output(jsonl, "/params", &prepared.output);
                    }
                } else {
                    emit_chat_output(jsonl, "/params", &prepared.output);
                }
            }
            Err(caffeine_cli::params::ParamsError::InvalidArguments(message)) => {
                emit_chat_error(jsonl, "invalid_arguments", &message);
            }
            Err(caffeine_cli::params::ParamsError::Runtime(message)) => {
                emit_chat_error(jsonl, "command_error", &message);
            }
        },
        "reasoning" | "thinking" | "effort" => {
            match caffeine_cli::params::prepare_reasoning(&snapshot.settings, &args_vec) {
                Ok(prepared) => {
                    if let Some(updates) = prepared.updates {
                        if let Err(error) = save_config_updates(&updates) {
                            emit_chat_error(jsonl, "config_write_error", &error);
                        } else {
                            caffeine_cli::config::merge(&mut snapshot.settings, &updates);
                            emit_chat_output(jsonl, &format!("/{command}"), &prepared.output);
                        }
                    } else {
                        emit_chat_output(jsonl, &format!("/{command}"), &prepared.output);
                    }
                }
                Err(caffeine_cli::params::ParamsError::InvalidArguments(message)) => {
                    emit_chat_error(jsonl, "invalid_arguments", &message);
                }
                Err(caffeine_cli::params::ParamsError::Runtime(message)) => {
                    emit_chat_error(jsonl, "command_error", &message);
                }
            }
        }
        "model" => {
            if args.is_empty() {
                emit_chat_output(jsonl, "/model", model);
            } else {
                match caffeine_cli::selection::prepare(
                    &snapshot.settings,
                    &["model".to_owned(), args.to_owned()],
                ) {
                    Ok(Some(prepared)) => {
                        if let Some(updates) = prepared.updates {
                            if let Err(error) = save_config_updates(&updates) {
                                emit_chat_error(jsonl, "config_write_error", &error);
                            } else {
                                caffeine_cli::config::merge(&mut snapshot.settings, &updates);
                                *model = args.to_owned();
                                emit_chat_output(
                                    jsonl,
                                    "/model",
                                    &format!("Model changed to {args}"),
                                );
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let (code, message, _) = selection_error(error);
                        emit_chat_error(jsonl, code, &message);
                    }
                }
            }
        }
        "provider" => {
            if args.is_empty() {
                emit_chat_output(jsonl, "/provider", &provider.name);
            } else {
                match caffeine_cli::selection::prepare(
                    &snapshot.settings,
                    &["provider".to_owned(), args.to_owned()],
                ) {
                    Ok(Some(prepared)) => {
                        if let Some(updates) = prepared.updates {
                            let mut candidate = snapshot.settings.clone();
                            caffeine_cli::config::merge(&mut candidate, &updates);
                            match caffeine_cli::provider::current(&serde_json::Value::Object(
                                candidate.clone(),
                            )) {
                                Ok(new_provider) => {
                                    if let Some(variable) =
                                        missing_credential(&new_provider, snapshot)
                                    {
                                        emit_chat_error(
                                            jsonl,
                                            "missing_credential",
                                            &format!(
                                                "set the configured provider credential variable `{variable}`"
                                            ),
                                        );
                                    } else if let Err(error) = save_config_updates(&updates) {
                                        emit_chat_error(jsonl, "config_write_error", &error);
                                    } else {
                                        snapshot.settings = candidate;
                                        *model = snapshot
                                            .settings
                                            .get("model")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned();
                                        *provider = new_provider;
                                        emit_chat_output(
                                            jsonl,
                                            "/provider",
                                            &format!("Provider changed to {args}"),
                                        );
                                    }
                                }
                                Err(error) => {
                                    emit_chat_error(jsonl, "provider_config_error", &error.message)
                                }
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let (code, message, _) = selection_error(error);
                        emit_chat_error(jsonl, code, &message);
                    }
                }
            }
        }
        "title" => {
            if args.is_empty() {
                emit_chat_output(jsonl, "/title", session.title().unwrap_or("Untitled"));
            } else {
                session.set_title(Some(args));
                match session.save() {
                    Ok(()) => emit_chat_output(jsonl, "/title", args),
                    Err(error) => emit_chat_error(jsonl, "chat_save_error", &error),
                }
            }
        }
        "goal" => {
            let text = args.trim();
            let word = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if word.is_empty() {
                emit_chat_output(jsonl, "/goal", &describe_goal(session.goal()));
            } else if let Some(amount) = word.strip_prefix("limit ") {
                let rounds = amount.parse::<u64>().ok().filter(|rounds| *rounds > 0);
                let Some(rounds) = rounds else {
                    emit_chat_error(jsonl, "invalid_arguments", "usage: /goal limit <rounds>");
                    return ChatCommand::Next;
                };
                let mut goal_settings = serde_json::Map::new();
                goal_settings.insert("limit".to_owned(), serde_json::json!(rounds));
                let mut updates = serde_json::Map::new();
                updates.insert("goal".to_owned(), serde_json::Value::Object(goal_settings));
                match save_config_updates(&updates) {
                    Ok(()) => {
                        caffeine_cli::config::merge(&mut snapshot.settings, &updates);
                        emit_chat_output(
                            jsonl,
                            "/goal",
                            &format!("A goal is paused after {rounds} rounds in a row"),
                        );
                    }
                    Err(error) => emit_chat_error(jsonl, "config_write_error", &error),
                }
            } else if matches!(
                word.as_str(),
                "pause" | "resume" | "finish" | "fail" | "clear" | "edit"
            ) {
                let Some((goal_text, _)) = session.goal() else {
                    emit_chat_error(jsonl, "command_error", "There is no goal");
                    return ChatCommand::Next;
                };
                if word == "edit" {
                    emit_chat_output(jsonl, "/goal", &goal_text);
                } else if word == "clear" {
                    session.set_goal(None);
                    match session.save() {
                        Ok(()) => emit_chat_output(jsonl, "/goal", "Goal cleared"),
                        Err(error) => emit_chat_error(jsonl, "chat_save_error", &error),
                    }
                } else {
                    let state = match word.as_str() {
                        "pause" => "paused",
                        "finish" => "finished",
                        "fail" => "failed",
                        _ => "active",
                    };
                    session.set_goal(Some((&goal_text, state)));
                    match session.save() {
                        Ok(()) => {
                            emit_chat_output(jsonl, "/goal", &describe_goal(session.goal()));
                            if state == "active" {
                                return ChatCommand::Respond(goal_prompt(&goal_text));
                            }
                        }
                        Err(error) => emit_chat_error(jsonl, "chat_save_error", &error),
                    }
                }
            } else {
                session.set_goal(Some((text, "active")));
                match session.save() {
                    Ok(()) => {
                        emit_chat_output(jsonl, "/goal", &describe_goal(session.goal()));
                        return ChatCommand::Respond(goal_prompt(text));
                    }
                    Err(error) => emit_chat_error(jsonl, "chat_save_error", &error),
                }
            }
        }
        "context" => match caffeine_cli::context::prepare_limits(snapshot, &args_vec) {
            Ok(updates) => {
                let mut failed = false;
                if let Some(updates) = updates {
                    if let Err(error) = save_config_updates(&updates) {
                        emit_chat_error(jsonl, "config_write_error", &error);
                        failed = true;
                    } else {
                        caffeine_cli::config::merge(&mut snapshot.settings, &updates);
                    }
                }
                if !failed {
                    emit_chat_output(
                        jsonl,
                        "/context",
                        &caffeine_cli::context::report(snapshot, prompt, &session.messages),
                    );
                }
            }
            Err(message) => emit_chat_error(jsonl, "invalid_arguments", &message),
        },
        "compact" => {
            if session.messages.is_empty() {
                emit_chat_output(jsonl, "/compact", "Nothing to compact");
            } else {
                match caffeine_cli::runtime::Runtime::from_snapshot(snapshot.clone(), cwd) {
                    Ok(runtime) => {
                        match caffeine_cli::context::compact(
                            &runtime,
                            &mut session.messages,
                            args,
                            &caffeine_cli::paths::install_root(),
                        ) {
                            Ok(output) => match session.save() {
                                Ok(()) => emit_chat_output(jsonl, "/compact", &output),
                                Err(error) => emit_chat_error(jsonl, "chat_save_error", &error),
                            },
                            Err(error) => emit_chat_error(jsonl, error.code, &error.message),
                        }
                    }
                    Err(error) => emit_chat_error(jsonl, error.code, &error.message),
                }
            }
        }
        "cwd" => {
            if args.is_empty() {
                emit_chat_output(jsonl, "/cwd", &cwd.display().to_string());
            } else if let Err(error) = std::env::set_current_dir(expand_path(args)) {
                emit_chat_error(jsonl, "cwd_error", &error.to_string());
            } else {
                match std::env::current_dir() {
                    Err(error) => emit_chat_error(jsonl, "cwd_error", &error.to_string()),
                    Ok(new_cwd) => match caffeine_cli::agent::system_prompt(snapshot, &new_cwd) {
                        Err(error) => emit_chat_error(jsonl, "prompt_error", &error),
                        Ok(new_prompt) => {
                            *cwd = new_cwd;
                            *prompt = new_prompt;
                            emit_chat_output(
                                jsonl,
                                "/cwd",
                                &format!("Working directory changed to {}", cwd.display()),
                            );
                        }
                    },
                }
            }
        }
        "clear" => emit_chat_output(
            jsonl,
            "/clear",
            "Use `caffeine chat clear <id>` from outside the chat.",
        ),
        _ => emit_chat_error(
            jsonl,
            "unknown_command",
            &format!("unknown command: /{command}"),
        ),
    }
    ChatCommand::Next
}

fn params_command(args: &[String]) -> Option<ExitCode> {
    let command = args.first()?.as_str();
    if !matches!(command, "params" | "reasoning") {
        return None;
    }
    let output = ErrorOutput::Human;
    let snapshot = match load_base_snapshot() {
        Ok(snapshot) => snapshot,
        Err(error) => return Some(fail("config_error", &error, false, output, 1)),
    };
    let tail = &args[1..];
    let prepared = match command {
        "params" => caffeine_cli::params::prepare_params(&snapshot.settings, tail),
        "reasoning" => caffeine_cli::params::prepare_reasoning(&snapshot.settings, tail),
        _ => return None,
    };
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(caffeine_cli::params::ParamsError::InvalidArguments(message)) => {
            return Some(fail("invalid_arguments", &message, false, output, 2));
        }
        Err(caffeine_cli::params::ParamsError::Runtime(message)) => {
            return Some(fail("command_error", &message, false, output, 1));
        }
    };
    if let Some(updates) = prepared.updates {
        let root = match config_write_root() {
            Ok(root) => root,
            Err(error) => return Some(fail("config_error", &error, false, output, 1)),
        };
        if let Err(error) = caffeine_cli::config::set_values(&root, &updates) {
            return Some(fail("config_write_error", &error, false, output, 1));
        }
    }
    println!("{}", prepared.output);
    Some(ExitCode::SUCCESS)
}

fn expand_path(value: &str) -> std::path::PathBuf {
    if value == "~" {
        return std::env::var_os("HOME")
            .map_or_else(|| std::path::PathBuf::from(value), std::path::PathBuf::from);
    }
    if let Some(rest) = value.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return std::path::PathBuf::from(home).join(rest);
    }
    std::path::PathBuf::from(value)
}

fn read_chat_line<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::with_capacity(256);
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let count = newline.map_or(available.len(), |index| index + 1);
        if bytes.len().saturating_add(count) > limit {
            reader.consume(count);
            loop {
                let (count, found_newline) = {
                    let available = reader.fill_buf()?;
                    if available.is_empty() {
                        break;
                    }
                    let newline = available.iter().position(|byte| *byte == b'\n');
                    (
                        newline.map_or(available.len(), |index| index + 1),
                        newline.is_some(),
                    )
                };
                reader.consume(count);
                if found_newline {
                    break;
                }
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "input exceeded the 1 MiB limit",
            ));
        }
        bytes.extend_from_slice(&available[..count]);
        reader.consume(count);
        if newline.is_some() {
            break;
        }
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
}

fn emit_turn_event(event: caffeine_cli::agent::TurnEvent, jsonl: bool) {
    let mut stdout = io::stdout().lock();
    match event {
        caffeine_cli::agent::TurnEvent::TextDelta(text) if jsonl => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::json!({"type":"text_delta","text":text})
            );
        }
        caffeine_cli::agent::TurnEvent::Completed {
            provider,
            model,
            usage,
        } if jsonl => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::json!({"type":"completed","provider":provider,"model":model,"usage":usage})
            );
        }
        caffeine_cli::agent::TurnEvent::ToolStart { id, name } if jsonl => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::json!({"type":"tool_start","id":id,"name":name})
            );
        }
        caffeine_cli::agent::TurnEvent::ToolResult { id, name, result } if jsonl => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::json!({"type":"tool_result","id":id,"name":name,"result":result})
            );
        }
        caffeine_cli::agent::TurnEvent::TextDelta(text) => {
            let _ = write!(stdout, "{text}");
        }
        caffeine_cli::agent::TurnEvent::ToolStart { name, .. } => eprintln!("[tool start: {name}]"),
        caffeine_cli::agent::TurnEvent::ToolResult { name, result, .. } => {
            eprintln!("[tool result: {name}]\n{result}")
        }
        caffeine_cli::agent::TurnEvent::Completed { .. } => {
            let _ = writeln!(stdout);
        }
    }
    let _ = stdout.flush();
}

fn chat(
    mut snapshot: caffeine_cli::config::Snapshot,
    args: &[String],
    launch: &caffeine_cli::cli::Launch,
) -> ExitCode {
    let mut jsonl = false;
    let mut allow_tools = false;
    let mut id = None;
    for arg in args {
        match arg.as_str() {
            "--jsonl" if !jsonl => jsonl = true,
            "--tools" if !allow_tools => allow_tools = true,
            value if value.starts_with('-') => {
                return fail(
                    "invalid_arguments",
                    &format!("unknown chat option: {value}"),
                    false,
                    if jsonl {
                        ErrorOutput::JsonLines
                    } else {
                        ErrorOutput::Human
                    },
                    2,
                );
            }
            value if id.is_none() => id = Some(value),
            _ => {
                return fail(
                    "invalid_arguments",
                    "usage: caffeine chat [--tools] [--jsonl] [<id>]",
                    false,
                    if jsonl {
                        ErrorOutput::JsonLines
                    } else {
                        ErrorOutput::Human
                    },
                    2,
                );
            }
        }
    }
    let error_output = if jsonl {
        ErrorOutput::JsonLines
    } else {
        ErrorOutput::Human
    };
    let mut cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => return fail("runtime_error", &error.to_string(), false, error_output, 1),
    };
    let paths =
        match caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root()) {
            Ok(paths) => paths,
            Err(error) => return fail("config_error", &error, false, error_output, 1),
        };
    let mut session = match id {
        Some(id) => match caffeine_cli::chat_store::Chat::open(&paths.state_home, id) {
            Ok(chat) => Some(chat),
            Err(error) => return fail("chat_open_error", &error, false, error_output, 1),
        },
        None => None,
    };
    if let Some(session) = &session {
        caffeine_cli::config::merge(&mut snapshot.settings, &session.settings);
    }
    caffeine_cli::config::apply_launch_overrides(&mut snapshot, launch.config.as_ref());
    let mut prompt = match caffeine_cli::agent::system_prompt(&snapshot, &cwd) {
        Ok(prompt) => prompt,
        Err(error) => return fail("prompt_error", &error, false, error_output, 1),
    };
    let settings = serde_json::Value::Object(snapshot.settings.clone());
    let (mut provider, mut model) = match caffeine_cli::provider::selected(&settings) {
        Ok(selected) => selected,
        Err(error) => return provider_failure(error, error_output),
    };
    if let Some(variable) = missing_credential(&provider, &snapshot) {
        return fail(
            "missing_credential",
            &format!("set the configured provider credential variable `{variable}`"),
            false,
            error_output,
            1,
        );
    }
    if session.is_none() {
        session = Some(
            match caffeine_cli::chat_store::Chat::create(&paths.state_home, &cwd) {
                Ok(chat) => chat,
                Err(error) => return fail("chat_create_error", &error, false, error_output, 1),
            },
        );
        if launch.isolated {
            let settings = launch.config.clone().unwrap_or_default();
            if let Err(error) = session
                .as_mut()
                .expect("new chat was created")
                .save_settings(settings)
            {
                return fail("chat_config_save_error", &error, false, error_output, 1);
            }
        }
    };
    let mut session = session.expect("chat is open");
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"session_started","id":session.id})
        );
    } else {
        eprintln!(
            "Chat {} — enter /help for commands or /exit to quit",
            session.id
        );
    }
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut turn_failed = false;
    let mut interrupted = false;
    let mut pending_input: Option<String> = None;
    let mut goal_rounds = 0u64;
    let mut goal_idle = 0u64;
    loop {
        if caffeine_cli::cancel::requested() {
            interrupted = true;
            break;
        }
        let turn_input = if let Some(input) = pending_input.take() {
            input
        } else {
            if !jsonl {
                eprint!("You> ");
                let _ = io::stderr().flush();
            }
            let line = match read_chat_line(&mut input, 1024 * 1024) {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(error)
                    if error.kind() == io::ErrorKind::Interrupted
                        && caffeine_cli::cancel::requested() =>
                {
                    interrupted = true;
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    if jsonl {
                        println!(
                            "{}",
                            serde_json::json!({"type":"error","code":"input_too_large","message":error.to_string(),"retryable":false})
                        );
                    } else {
                        eprintln!("Error: {error}");
                    }
                    continue;
                }
                Err(error) => {
                    return fail("input_error", &error.to_string(), false, error_output, 1);
                }
            };
            let text = line.trim();
            if matches!(text, "exit" | "quit") {
                break;
            }
            if text.is_empty() {
                continue;
            }
            let mut command_context = ChatCommandContext {
                session: &mut session,
                snapshot: &mut snapshot,
                provider: &mut provider,
                model: &mut model,
                cwd: &mut cwd,
                prompt: &mut prompt,
            };
            let command = chat_command(text, &mut command_context, jsonl);
            match command {
                ChatCommand::Done => break,
                ChatCommand::Next => continue,
                ChatCommand::Respond(input) => input,
            }
        };
        if model.is_empty() {
            emit_chat_error(
                jsonl,
                "provider_error",
                "No model is set. Run /model to choose one.",
            );
            continue;
        }
        let (_, limit) = caffeine_cli::context::limits(&snapshot);
        let mut estimate = caffeine_cli::context::estimate_messages(&session.messages)
            .saturating_add(turn_input.len() as u64 / 4);
        if !session.messages.is_empty() && estimate >= limit {
            match caffeine_cli::runtime::Runtime::from_snapshot(snapshot.clone(), &cwd) {
                Ok(runtime) => match caffeine_cli::context::compact(
                    &runtime,
                    &mut session.messages,
                    "",
                    &caffeine_cli::paths::install_root(),
                ) {
                    Ok(_) => {
                        if let Err(error) = session.save() {
                            return fail("chat_save_error", &error, false, error_output, 1);
                        }
                        estimate = caffeine_cli::context::estimate_messages(&session.messages)
                            .saturating_add(turn_input.len() as u64 / 4);
                    }
                    Err(error) => {
                        emit_chat_error(jsonl, error.code, &error.message);
                        continue;
                    }
                },
                Err(error) => {
                    emit_chat_error(jsonl, error.code, &error.message);
                    continue;
                }
            }
        }
        if estimate >= limit {
            emit_chat_error(
                jsonl,
                "context_limit",
                &format!(
                    "The message does not fit the context limit of {limit} tokens. See /context."
                ),
            );
            continue;
        }
        let cancel = caffeine_cli::cancel::Token::new();
        let mut had_tool = false;
        let result = caffeine_cli::agent::run_turn(
            caffeine_cli::agent::TurnRequest {
                provider: &provider,
                model: &model,
                snapshot: &snapshot,
                system_prompt: prompt.clone(),
                input: &turn_input,
                messages: &mut session.messages,
                allow_tools,
                cancel: &cancel,
            },
            |event| {
                if matches!(&event, caffeine_cli::agent::TurnEvent::ToolStart { .. }) {
                    had_tool = true;
                }
                emit_turn_event(event, jsonl);
            },
        );
        if let Ok(turn) = &result {
            session.record_turn(&turn.provider, &turn.model, &turn.usage);
        }
        if let Err(error) = session.save() {
            return fail("chat_save_error", &error, false, error_output, 1);
        }
        if let Err(error) = result {
            let (code, retryable) = provider_error_fields(error.kind);
            if jsonl {
                println!(
                    "{}",
                    serde_json::json!({"type":"error","code":code,"message":error.message,"retryable":retryable})
                );
            } else {
                println!();
                eprintln!("Error: {}", error.message);
            }
            turn_failed = true;
            if error.kind == FailureKind::Cancelled {
                interrupted = true;
                break;
            }
            if !retryable {
                break;
            }
        } else {
            turn_failed = false;
            if let Some((goal_text, state)) = session.goal()
                && state == "active"
            {
                let goal_limit = snapshot
                    .settings
                    .get("goal")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|values| values.get("limit"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(50);
                if had_tool {
                    goal_idle = 0;
                } else {
                    goal_idle = goal_idle.saturating_add(1);
                }
                goal_rounds = goal_rounds.saturating_add(1);
                if goal_idle >= 2 || goal_rounds >= goal_limit {
                    session.set_goal(Some((&goal_text, "paused")));
                    if let Err(error) = session.save() {
                        return fail("chat_save_error", &error, false, error_output, 1);
                    }
                    let reason = if goal_idle >= 2 {
                        "no progress".to_owned()
                    } else {
                        format!("{goal_limit} rounds")
                    };
                    if jsonl {
                        println!(
                            "{}",
                            serde_json::json!({"type":"command_output","command":"/goal","output":format!("Goal paused after {reason}. It goes on with /goal resume.")})
                        );
                    } else {
                        eprintln!("Goal paused after {reason}. It goes on with /goal resume.");
                    }
                    continue;
                }
                pending_input = Some(goal_prompt(&goal_text));
                continue;
            }
        }
    }
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"session_ended","id":session.id})
        );
    }
    if interrupted {
        ExitCode::from(130)
    } else if turn_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn chat_management(args: &[String]) -> Option<ExitCode> {
    let action = args.first().map(String::as_str)?;
    if !["list", "clear", "export", "title"].contains(&action) {
        return None;
    }
    let paths =
        match caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root()) {
            Ok(paths) => paths,
            Err(error) => return Some(fail("config_error", &error, false, ErrorOutput::Human, 1)),
        };
    match action {
        "list" => {
            let json = args.get(1).is_some_and(|arg| arg == "--json");
            if args.len() != 1 + usize::from(json) {
                return Some(fail(
                    "invalid_arguments",
                    "usage: caffeine chat list [--json]",
                    false,
                    ErrorOutput::Human,
                    2,
                ));
            }
            let chats = match caffeine_cli::chat_store::list_chats(&paths.state_home) {
                Ok(chats) => chats,
                Err(error) => {
                    return Some(fail(
                        "chat_list_error",
                        &error,
                        false,
                        if json {
                            ErrorOutput::Json
                        } else {
                            ErrorOutput::Human
                        },
                        1,
                    ));
                }
            };
            if json {
                let entries = chats
                    .iter()
                    .map(|chat| {
                        serde_json::json!({
                            "id": chat.id,
                            "created_at": chat.created_at,
                            "updated_at": chat.updated_at,
                            "provider": chat.provider,
                            "model": chat.model,
                            "title": chat.title,
                            "turns": chat.turns,
                            "usage": chat.usage
                        })
                    })
                    .collect::<Vec<_>>();
                println!("{}", serde_json::json!({"chats":entries}));
            } else if chats.is_empty() {
                println!("No chats.");
            } else {
                for chat in chats {
                    println!("{}\t{}", chat.id, chat.created_at);
                }
            }
            Some(ExitCode::SUCCESS)
        }
        "clear" => {
            if args.len() != 2 {
                return Some(fail(
                    "invalid_arguments",
                    "usage: caffeine chat clear <id>",
                    false,
                    ErrorOutput::Human,
                    2,
                ));
            }
            match caffeine_cli::chat_store::clear_chat(&paths.state_home, &args[1]) {
                Ok(()) => {
                    println!("Cleared chat {}", args[1]);
                    Some(ExitCode::SUCCESS)
                }
                Err(error) => Some(fail(
                    "chat_clear_error",
                    &error,
                    false,
                    ErrorOutput::Human,
                    1,
                )),
            }
        }
        "title" => {
            if args.len() < 2 {
                return Some(fail(
                    "invalid_arguments",
                    "usage: caffeine chat title <id> [<text...>]",
                    false,
                    ErrorOutput::Human,
                    2,
                ));
            }
            let mut chat = match caffeine_cli::chat_store::Chat::open(&paths.state_home, &args[1]) {
                Ok(chat) => chat,
                Err(error) => {
                    return Some(fail(
                        "chat_open_error",
                        &error,
                        false,
                        ErrorOutput::Human,
                        1,
                    ));
                }
            };
            if args.len() == 2 {
                println!("{}", chat.title().unwrap_or("This chat has no title"));
            } else {
                let title = args[2..].join(" ");
                chat.set_title(Some(&title));
                if let Err(error) = chat.save() {
                    return Some(fail(
                        "chat_save_error",
                        &error,
                        false,
                        ErrorOutput::Human,
                        1,
                    ));
                }
                println!("Chat named {title}");
            }
            Some(ExitCode::SUCCESS)
        }
        "export" => {
            let jsonl = args.get(2).is_some_and(|arg| arg == "--jsonl");
            if args.len() != 2 + usize::from(jsonl) {
                return Some(fail(
                    "invalid_arguments",
                    "usage: caffeine chat export <id> [--jsonl]",
                    false,
                    ErrorOutput::Human,
                    2,
                ));
            }
            let chat = match caffeine_cli::chat_store::Chat::open(&paths.state_home, &args[1]) {
                Ok(chat) => chat,
                Err(error) => {
                    return Some(fail(
                        "chat_export_error",
                        &error,
                        false,
                        ErrorOutput::Human,
                        1,
                    ));
                }
            };
            if jsonl {
                for message in chat.messages {
                    println!("{}", message);
                }
            } else {
                match serde_json::to_string(&chat.messages) {
                    Ok(value) => println!("{value}"),
                    Err(error) => {
                        return Some(fail(
                            "chat_export_error",
                            &error.to_string(),
                            false,
                            ErrorOutput::Human,
                            1,
                        ));
                    }
                }
            }
            Some(ExitCode::SUCCESS)
        }
        _ => None,
    }
}

fn load_snapshot(
    launch: &caffeine_cli::cli::Launch,
) -> Result<caffeine_cli::config::Snapshot, String> {
    let mut snapshot = load_base_snapshot()?;
    caffeine_cli::config::apply_launch_overrides(&mut snapshot, launch.config.as_ref());
    Ok(snapshot)
}

fn load_base_snapshot() -> Result<caffeine_cli::config::Snapshot, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let paths = caffeine_cli::paths::Paths::from_environment(caffeine_cli::paths::install_root())?;
    let roots = paths.roots(&cwd, &paths.trust_answers(), false)?;
    let mut snapshot = caffeine_cli::config::load(&roots)?;
    snapshot.environment.extend(
        std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?))),
    );
    Ok(snapshot)
}

fn list_models(snapshot: &caffeine_cli::config::Snapshot, json: bool) -> ExitCode {
    let error_output = if json {
        ErrorOutput::Json
    } else {
        ErrorOutput::Human
    };
    let settings = serde_json::Value::Object(snapshot.settings.clone());
    let provider = match caffeine_cli::provider::current(&settings) {
        Ok(provider) => provider,
        Err(error) => return provider_failure(error, error_output),
    };
    if let Some(variable) = missing_credential(&provider, snapshot) {
        return fail(
            "missing_credential",
            &format!("set the configured provider credential variable `{variable}`"),
            false,
            error_output,
            1,
        );
    }
    let models = match provider.models(&snapshot.environment) {
        Ok(models) => models,
        Err(error) => return provider_failure(error, error_output),
    };
    if json {
        println!(
            "{}",
            serde_json::json!({"provider": provider.name, "models": models})
        );
    } else {
        for model in models {
            println!("{model}");
        }
    }
    ExitCode::SUCCESS
}

fn ask(snapshot: &caffeine_cli::config::Snapshot, args: &[String]) -> ExitCode {
    let mut jsonl = false;
    let mut allow_tools = false;
    let mut index = 0;
    while let Some(option) = args.get(index).map(String::as_str) {
        match option {
            "--jsonl" if !jsonl => jsonl = true,
            "--tools" if !allow_tools => allow_tools = true,
            value if value.starts_with("--") => {
                let output = if jsonl {
                    ErrorOutput::JsonLines
                } else {
                    ErrorOutput::Human
                };
                return fail(
                    "invalid_arguments",
                    &format!("unknown ask option: {value}"),
                    false,
                    output,
                    2,
                );
            }
            _ => break,
        }
        index += 1;
    }
    let words = &args[index..];
    let error_output = if jsonl {
        ErrorOutput::JsonLines
    } else {
        ErrorOutput::Human
    };
    if words.is_empty() {
        return fail(
            "invalid_arguments",
            "usage: caffeine ask [--tools] [--jsonl] <text...>",
            false,
            error_output,
            2,
        );
    }
    let input = words.join(" ");
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => return fail("runtime_error", &error.to_string(), false, error_output, 1),
    };
    let prompt = match caffeine_cli::agent::system_prompt(snapshot, &cwd) {
        Ok(prompt) => prompt,
        Err(error) => return fail("prompt_error", &error, false, error_output, 1),
    };
    let settings = serde_json::Value::Object(snapshot.settings.clone());
    let (provider, model) = match caffeine_cli::provider::selected(&settings) {
        Ok(selected) => selected,
        Err(error) => return provider_failure(error, error_output),
    };
    if let Some(variable) = missing_credential(&provider, snapshot) {
        return fail(
            "missing_credential",
            &format!("set the configured provider credential variable `{variable}`"),
            false,
            error_output,
            1,
        );
    }
    let mut stdout = io::stdout().lock();
    let mut messages = Vec::new();
    let cancel = caffeine_cli::cancel::Token::new();
    let result = caffeine_cli::agent::run_turn(
        caffeine_cli::agent::TurnRequest {
            provider: &provider,
            model: &model,
            snapshot,
            system_prompt: prompt,
            input: &input,
            messages: &mut messages,
            allow_tools,
            cancel: &cancel,
        },
        |event| {
            let completed = matches!(&event, caffeine_cli::agent::TurnEvent::Completed { .. });
            let rendered = match event {
                caffeine_cli::agent::TurnEvent::TextDelta(text) if jsonl => {
                    serde_json::json!({"type":"text_delta","text":text}).to_string()
                }
                caffeine_cli::agent::TurnEvent::Completed { provider, model, usage } if jsonl => {
                    serde_json::json!({"type":"completed","provider":provider,"model":model,"usage":usage}).to_string()
                }
                caffeine_cli::agent::TurnEvent::ToolStart { id, name } if jsonl => {
                    serde_json::json!({"type":"tool_start","id":id,"name":name}).to_string()
                }
                caffeine_cli::agent::TurnEvent::ToolResult { id, name, result } if jsonl => {
                    serde_json::json!({"type":"tool_result","id":id,"name":name,"result":result}).to_string()
                }
                caffeine_cli::agent::TurnEvent::ToolStart { id: _, name } => {
                    eprintln!("[tool start: {name}]");
                    return;
                }
                caffeine_cli::agent::TurnEvent::ToolResult { id: _, name, result } => {
                    eprintln!("[tool result: {name}]\n{result}");
                    return;
                }
                caffeine_cli::agent::TurnEvent::TextDelta(text) => text,
                caffeine_cli::agent::TurnEvent::Completed { .. } => return,
            };
            let _ = stdout.write_all(rendered.as_bytes());
            if jsonl || completed {
                let _ = stdout.write_all(b"\n");
            }
            let _ = stdout.flush();
        },
    );
    match result {
        Ok(_) => {
            if !jsonl {
                let _ = stdout.write_all(b"\n");
                let _ = stdout.flush();
            }
            ExitCode::SUCCESS
        }
        Err(error) => provider_failure(error, error_output),
    }
}

fn main() -> ExitCode {
    caffeine_cli::cancel::reset();
    if let Err(error) = caffeine_cli::cancel::install_signal_handlers() {
        return fail("runtime_error", &error, false, ErrorOutput::Human, 1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("caffeine {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let mut launch = match caffeine_cli::cli::parse_args(args) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::FAILURE;
        }
    };
    caffeine_cli::cli::normalize_aliases(&mut launch);
    if launch
        .session
        .as_deref()
        .is_some_and(|session| !session.is_empty())
    {
        return fail(
            "session_routing_not_implemented",
            "session routing is not implemented in the native runtime",
            false,
            ErrorOutput::Human,
            2,
        );
    }

    if launch
        .command
        .first()
        .is_some_and(|command| matches!(command.as_str(), "help" | "?"))
    {
        let json = match launch.command.as_slice() {
            [_, option] if option == "--json" => true,
            [_] => false,
            _ => {
                return fail(
                    "invalid_arguments",
                    "usage: caffeine help [--json]",
                    false,
                    ErrorOutput::Human,
                    2,
                );
            }
        };
        match caffeine_cli::commands::render(json) {
            Ok(output) => {
                println!("{output}");
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                return fail(
                    "runtime_error",
                    &error.to_string(),
                    false,
                    ErrorOutput::Human,
                    1,
                );
            }
        }
    }

    if launch.command == ["--help"] {
        match caffeine_cli::commands::render(false) {
            Ok(output) => {
                println!("{output}");
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                return fail(
                    "runtime_error",
                    &error.to_string(),
                    false,
                    ErrorOutput::Human,
                    1,
                );
            }
        }
    }

    if launch
        .command
        .first()
        .is_some_and(|command| matches!(command.as_str(), "exit" | "quit"))
    {
        return ExitCode::SUCCESS;
    }

    if launch.command.first().map(String::as_str) == Some("config") {
        if launch.isolated || launch.config.is_some() {
            return fail(
                "unsupported_launch_option",
                "config operations do not accept --isolated or process-local --config",
                false,
                ErrorOutput::Json,
                2,
            );
        }
        return config_command(&launch.command).unwrap_or(ExitCode::FAILURE);
    }

    if launch.command.first().map(String::as_str) == Some("cwd") {
        if launch.command.len() > 2 {
            return fail(
                "invalid_arguments",
                "usage: caffeine cwd [path]",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        if let Some(path) = launch.command.get(1)
            && let Err(error) = std::env::set_current_dir(expand_path(path))
        {
            return fail(
                "cwd_error",
                &error.to_string(),
                false,
                ErrorOutput::Human,
                1,
            );
        }
        match std::env::current_dir() {
            Ok(cwd) if launch.command.len() == 1 => println!("{}", cwd.display()),
            Ok(cwd) => println!("Working directory changed to {}", cwd.display()),
            Err(error) => {
                return fail(
                    "cwd_error",
                    &error.to_string(),
                    false,
                    ErrorOutput::Human,
                    1,
                );
            }
        }
        return ExitCode::SUCCESS;
    }

    if launch
        .command
        .first()
        .is_some_and(|command| matches!(command.as_str(), "params" | "reasoning"))
    {
        if launch.isolated || launch.config.is_some() {
            return fail(
                "unsupported_launch_option",
                "params/reasoning writes the trusted personal config and does not accept launch overrides",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return params_command(&launch.command).unwrap_or(ExitCode::FAILURE);
    }

    if launch
        .command
        .first()
        .is_some_and(|command| matches!(command.as_str(), "model" | "provider"))
    {
        if launch.isolated || launch.config.is_some() {
            return fail(
                "unsupported_launch_option",
                "model/provider selection writes the trusted personal config and does not accept launch overrides",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return selection_command(&launch.command).unwrap_or(ExitCode::FAILURE);
    }

    if launch.command.first().map(String::as_str) == Some("goal") {
        return fail(
            "command_error",
            "Goal controls are available in interactive chat (/goal ...); native CLI has no external session routing.",
            false,
            ErrorOutput::Human,
            1,
        );
    }

    if launch.command.first().is_some_and(|command| {
        matches!(
            command.as_str(),
            "trust" | "init" | "cleanup" | "tips" | "sessions" | "info" | "plugins"
        )
    }) {
        if launch.config.is_some() || launch.isolated {
            return fail(
                "unsupported_launch_option",
                "this command does not accept launch overrides",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return ops_command(&launch.command).unwrap_or(ExitCode::FAILURE);
    }

    if launch
        .command
        .first()
        .is_some_and(|command| matches!(command.as_str(), "context" | "compact"))
    {
        if launch.config.is_some() || launch.isolated {
            return fail(
                "unsupported_launch_option",
                "this command does not accept launch overrides",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return context_command(&launch.command).unwrap_or(ExitCode::FAILURE);
    }

    if launch.command.first().map(String::as_str) == Some("acp") {
        if launch.command.len() != 1 || launch.config.is_some() || launch.isolated {
            return fail(
                "invalid_arguments",
                "usage: caffeine acp",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return caffeine_cli::acp::run();
    }

    if launch.command.first().map(String::as_str) == Some("serve") {
        if launch.config.is_some() || launch.isolated {
            return fail(
                "unsupported_launch_option",
                "serve does not accept launch overrides",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        let mut port = 0u16;
        let mut allow_tools = false;
        let mut index = 1;
        while index < launch.command.len() {
            match launch.command[index].as_str() {
                "--allow-tools" if !allow_tools => {
                    allow_tools = true;
                    index += 1;
                }
                "--port" if port == 0 && index + 1 < launch.command.len() => {
                    port = match launch.command[index + 1].parse() {
                        Ok(port) => port,
                        Err(_) => {
                            return fail(
                                "invalid_arguments",
                                "usage: caffeine serve [--port <port>] [--allow-tools]",
                                false,
                                ErrorOutput::Human,
                                2,
                            );
                        }
                    };
                    index += 2;
                }
                _ => {
                    return fail(
                        "invalid_arguments",
                        "usage: caffeine serve [--port <port>] [--allow-tools]",
                        false,
                        ErrorOutput::Human,
                        2,
                    );
                }
            }
        }
        return caffeine_cli::api::run(port, allow_tools);
    }

    if launch.command.first().map(String::as_str) == Some("mcp") {
        if launch.command.len() != 1 || launch.config.is_some() || launch.isolated {
            return fail(
                "invalid_arguments",
                "usage: caffeine mcp",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        return caffeine_cli::mcp::run();
    }

    let models_command = launch
        .command
        .first()
        .is_some_and(|command| command == "models");
    let ask_command = launch
        .command
        .first()
        .is_some_and(|command| command == "ask");
    let chat_command = launch.command.is_empty()
        || launch
            .command
            .first()
            .is_some_and(|command| command == "chat");
    if launch.isolated && !chat_command {
        return fail(
            "unsupported_launch_option",
            "--isolated is supported only when starting or resuming a chat",
            false,
            ErrorOutput::Human,
            2,
        );
    }
    let status_command = launch
        .command
        .first()
        .is_some_and(|command| command == "status");
    let models_json = match launch.command.as_slice() {
        [command] if command == "models" => false,
        [command, option] if command == "models" && option == "--json" => true,
        _ => {
            if models_command {
                return fail(
                    "invalid_arguments",
                    "usage: caffeine models [--json]",
                    false,
                    ErrorOutput::Human,
                    2,
                );
            }
            false
        }
    };
    let pipe_check = launch.command == ["pipe", "--check"];
    let status_json = match launch.command.as_slice() {
        [command] if command == "status" => false,
        [command, option] if command == "status" && option == "--json" => true,
        _ => {
            if status_command {
                return fail(
                    "invalid_arguments",
                    "usage: caffeine status [--json]",
                    false,
                    ErrorOutput::Human,
                    2,
                );
            }
            false
        }
    };
    if !models_command && !ask_command && !chat_command && !pipe_check && !status_command {
        return fail(
            "unsupported_command",
            "this command is not available in the native runtime; run `caffeine help --json` to inspect supported commands",
            false,
            ErrorOutput::Human,
            2,
        );
    }

    if launch.config.is_some() && !models_command && !ask_command && !chat_command {
        return fail(
            "unsupported_launch_option",
            "--config overrides are currently supported only by `ask`, `chat`, and `models`",
            false,
            ErrorOutput::Human,
            2,
        );
    }

    if status_command {
        return status(status_json);
    }

    if ask_command {
        let error_output = if launch.command.get(1).is_some_and(|arg| arg == "--jsonl") {
            ErrorOutput::JsonLines
        } else {
            ErrorOutput::Human
        };
        return ask(
            &match load_snapshot(&launch) {
                Ok(snapshot) => snapshot,
                Err(error) => return fail("config_error", &error, false, error_output, 1),
            },
            &launch.command[1..],
        );
    }

    if chat_command {
        let chat_args = launch.command.get(1..).unwrap_or_default();
        if launch.isolated
            && chat_args
                .first()
                .is_some_and(|action| matches!(action.as_str(), "list" | "clear" | "export"))
        {
            return fail(
                "unsupported_launch_option",
                "--isolated applies only to an interactive chat",
                false,
                ErrorOutput::Human,
                2,
            );
        }
        if let Some(result) = chat_management(chat_args) {
            return result;
        }
        let error_output = if launch.command.iter().any(|arg| arg == "--jsonl") {
            ErrorOutput::JsonLines
        } else {
            ErrorOutput::Human
        };
        let snapshot = match load_base_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => return fail("config_error", &error, false, error_output, 1),
        };
        let args = match chat_args.first().map(String::as_str) {
            Some("new") => &chat_args[1..],
            Some("resume") if chat_args.len() > 1 => &chat_args[1..],
            Some("resume") => {
                return chat_management(&["list".to_owned()]).unwrap_or(ExitCode::FAILURE);
            }
            _ => chat_args,
        };
        return chat(snapshot, args, &launch);
    }

    let snapshot = match load_snapshot(&launch) {
        Ok(config) => config,
        Err(error) => {
            return fail(
                "config_error",
                &error,
                false,
                if models_json {
                    ErrorOutput::Json
                } else {
                    ErrorOutput::Human
                },
                1,
            );
        }
    };
    if models_command {
        return list_models(&snapshot, models_json);
    }

    if pipe_check {
        println!("a0lite pipe 1");
        return ExitCode::SUCCESS;
    }

    fail(
        "unsupported_command",
        "this command is not available in the native runtime",
        false,
        ErrorOutput::Human,
        2,
    )
}
