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

fn provider_failure(error: caffeine_cli::provider::ProviderError, output: ErrorOutput) -> ExitCode {
    if error.kind == caffeine_cli::provider::FailureKind::Cancelled {
        return fail("cancelled", &error.message, false, output, 130);
    }
    let retryable = error.kind == caffeine_cli::provider::FailureKind::Retryable;
    fail(
        if retryable {
            "provider_retryable"
        } else {
            "provider_error"
        },
        &error.message,
        retryable,
        output,
        1,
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
            "Native commands: ask, chat, config, help, mcp, model, models, provider, pipe, status"
        );
        println!(
            "Shell tools require an explicit `--tools` grant. Session routing, API/ACP, and plugin execution are unavailable."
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

fn config_write_root() -> Result<std::path::PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let paths = caffeine_cli::paths::Paths::from_environment(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
    )?;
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
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => return fail("runtime_error", &error.to_string(), false, error_output, 1),
    };
    let paths = match caffeine_cli::paths::Paths::from_environment(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
    ) {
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
    let prompt = match caffeine_cli::agent::system_prompt(&snapshot, &cwd) {
        Ok(prompt) => prompt,
        Err(error) => return fail("prompt_error", &error, false, error_output, 1),
    };
    let settings = serde_json::Value::Object(snapshot.settings.clone());
    let (provider, model) = match caffeine_cli::provider::selected(&settings) {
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
    let cancellation = caffeine_cli::cancellation::CancellationToken::new();
    if let Err(error) = cancellation.install_ctrl_c() {
        return fail("signal_handler_error", &error, false, error_output, 1);
    }
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"session_started","id":session.id})
        );
    } else {
        eprintln!("Chat {} — enter /exit to quit", session.id);
    }
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut turn_failed = false;
    loop {
        if !jsonl {
            eprint!("You> ");
            let _ = io::stderr().flush();
        }
        let line = match read_chat_line(&mut input, 1024 * 1024) {
            Ok(Some(line)) => line,
            Ok(None) => break,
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
            Err(error) => return fail("input_error", &error.to_string(), false, error_output, 1),
        };
        let text = line.trim();
        if matches!(text, "/exit" | "/quit" | "exit" | "quit") {
            break;
        }
        if text.is_empty() {
            continue;
        }
        cancellation.reset();
        let result = caffeine_cli::agent::run_turn_with_cancellation(
            caffeine_cli::agent::TurnRequest {
                provider: &provider,
                model: &model,
                snapshot: &snapshot,
                system_prompt: prompt.clone(),
                input: text,
                messages: &mut session.messages,
                allow_tools,
            },
            &cancellation,
            |event| emit_turn_event(event, jsonl),
        );
        if let Err(error) = session.save() {
            return fail("chat_save_error", &error, false, error_output, 1);
        }
        if let Err(error) = result {
            if error.kind == caffeine_cli::provider::FailureKind::Cancelled {
                if jsonl {
                    println!("{}", serde_json::json!({"type":"cancelled"}));
                } else {
                    eprintln!("\nTurn cancelled.");
                }
                turn_failed = false;
                continue;
            }
            let retryable = error.kind == caffeine_cli::provider::FailureKind::Retryable;
            if jsonl {
                println!(
                    "{}",
                    serde_json::json!({"type":"error","code":if retryable {"provider_retryable"} else {"provider_error"},"message":error.message,"retryable":retryable})
                );
            } else {
                println!();
                eprintln!("Error: {}", error.message);
            }
            turn_failed = true;
            if !retryable {
                break;
            }
        } else {
            turn_failed = false;
        }
    }
    if jsonl {
        println!(
            "{}",
            serde_json::json!({"type":"session_ended","id":session.id})
        );
    }
    if turn_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn chat_management(args: &[String]) -> Option<ExitCode> {
    let action = args.first().map(String::as_str)?;
    if !["list", "clear", "export"].contains(&action) {
        return None;
    }
    let paths = match caffeine_cli::paths::Paths::from_environment(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
    ) {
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
                println!(
                    "{}",
                    serde_json::json!({"chats":chats.iter().map(|chat| serde_json::json!({"id":chat.id,"created_at":chat.created_at})).collect::<Vec<_>>()})
                );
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
    let paths = caffeine_cli::paths::Paths::from_environment(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
    )?;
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
    let cancellation = caffeine_cli::cancellation::CancellationToken::new();
    if let Err(error) = cancellation.install_ctrl_c() {
        return fail("signal_handler_error", &error, false, error_output, 1);
    }
    let result = caffeine_cli::agent::run_turn_with_cancellation(
        caffeine_cli::agent::TurnRequest {
            provider: &provider,
            model: &model,
            snapshot,
            system_prompt: prompt,
            input: &input,
            messages: &mut messages,
            allow_tools,
        },
        &cancellation,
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
        .is_some_and(|command| command == "help")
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
                return fail(
                    "invalid_arguments",
                    "usage: caffeine chat resume <id> [--tools] [--jsonl]",
                    false,
                    error_output,
                    2,
                );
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
