use crate::agent::TurnEvent;
use crate::cancel::Token;
use crate::chat_store::Chat;
use crate::config::Snapshot;
use crate::paths::Paths;
use crate::runtime::{Runtime, load_snapshot};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard};

const LINE_LIMIT: usize = 1024 * 1024;
const PROTOCOL_VERSION: u64 = 1;
const MAX_ACTIVE_PROMPTS: usize = 8;

struct Session {
    chat: Chat,
    snapshot: Snapshot,
    cwd: PathBuf,
}

struct AcpState {
    paths: Paths,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    active: Mutex<HashMap<String, Token>>,
    output: Mutex<io::Stdout>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn run() -> ExitCode {
    let paths = match Paths::from_environment(crate::paths::install_root()) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("ACP error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let state = Arc::new(AcpState {
        paths,
        sessions: Mutex::new(HashMap::new()),
        active: Mutex::new(HashMap::new()),
        output: Mutex::new(io::stdout()),
    });
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    loop {
        let line = match read_line_limited(&mut reader, LINE_LIMIT) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(AcpLineError::TooLarge) => {
                send_error(
                    &state,
                    Value::Null,
                    -32600,
                    "request exceeds the 1 MiB limit",
                );
                return ExitCode::FAILURE;
            }
            Err(AcpLineError::Io(error)) => {
                eprintln!("ACP input error: {error}");
                return ExitCode::FAILURE;
            }
        };
        let line = String::from_utf8_lossy(&line);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(_) => {
                send_error(&state, Value::Null, -32700, "invalid JSON");
                continue;
            }
        };
        handle_message(&state, message);
    }
    ExitCode::SUCCESS
}

#[derive(Debug)]
enum AcpLineError {
    TooLarge,
    Io(io::Error),
}

fn read_line_limited<R: BufRead>(
    reader: &mut R,
    limit: usize,
) -> Result<Option<Vec<u8>>, AcpLineError> {
    let mut output = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(AcpLineError::Io)?;
        if available.is_empty() {
            return Ok(if output.is_empty() {
                None
            } else {
                Some(output)
            });
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(available.len(), |index| index + 1);
        if output.len() + take > limit {
            return Err(AcpLineError::TooLarge);
        }
        output.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(Some(output));
        }
    }
}

fn send(state: &AcpState, value: Value) {
    let mut output = lock(&state.output);
    if serde_json::to_writer(&mut *output, &value).is_ok() {
        let _ = output.write_all(b"\n");
        let _ = output.flush();
    }
}

fn send_result(state: &AcpState, id: Value, result: Value) {
    send(state, json!({"jsonrpc":"2.0","id":id,"result":result}));
}

fn send_error(state: &AcpState, id: Value, code: i64, message: impl Into<String>) {
    send(
        state,
        json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message.into()}}),
    );
}

fn send_update(state: &AcpState, session_id: &str, update: Value) {
    send(
        state,
        json!({
            "jsonrpc":"2.0",
            "method":"session/update",
            "params":{"sessionId":session_id,"update":update}
        }),
    );
}

fn handle_message(state: &Arc<AcpState>, message: Value) {
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let id = message.get("id").cloned();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    match method.as_str() {
        "initialize" => {
            if let Some(id) = id {
                send_result(
                    state,
                    id,
                    json!({
                        "protocolVersion": PROTOCOL_VERSION,
                        "agentCapabilities":{"loadSession":false,"sessionCapabilities":{"resume":{}}},
                        "agentInfo":{"name":"caffeine","title":"Caffeine","version":env!("CARGO_PKG_VERSION")},
                        "authMethods":[]
                    }),
                );
            }
        }
        "session/new" => {
            let Some(id) = id else { return };
            match new_session(state, &params) {
                Ok((session_id, options)) => send_result(
                    state,
                    id,
                    json!({"sessionId":session_id,"configOptions":options}),
                ),
                Err(message) => send_error(state, id, -32603, message),
            }
        }
        "session/resume" => {
            let Some(id) = id else { return };
            match resume_session(state, &params) {
                Ok((session_id, options)) => send_result(
                    state,
                    id,
                    json!({"sessionId":session_id,"configOptions":options}),
                ),
                Err(message) => send_error(state, id, -32603, message),
            }
        }
        "session/set_config_option" => {
            let Some(id) = id else { return };
            match set_config_option(state, &params) {
                Ok(options) => send_result(state, id, json!({"configOptions":options})),
                Err(message) => send_error(state, id, -32603, message),
            }
        }
        "session/cancel" => {
            let Some(session_id) = params.get("sessionId").and_then(Value::as_str) else {
                if let Some(id) = id {
                    send_error(state, id, -32603, "`sessionId` must be a string");
                }
                return;
            };
            if let Some(token) = lock(&state.active).get(session_id) {
                token.request();
            }
            if let Some(id) = id {
                send_result(state, id, Value::Null);
            }
        }
        "session/prompt" => {
            let Some(id) = id else {
                if let Some(session_id) = params.get("sessionId").and_then(Value::as_str) {
                    send_error(state, Value::Null, -32600, "session/prompt requires an id");
                    let _ = session_id;
                }
                return;
            };
            let Some(session_id) = params
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
            else {
                send_error(state, id, -32603, "`sessionId` must be a string");
                return;
            };
            let Some(session) = lock(&state.sessions).get(&session_id).cloned() else {
                send_error(state, id, -32603, format!("No session for {session_id}"));
                return;
            };
            let text = match prompt_text(&params) {
                Ok(text) => text,
                Err(message) => {
                    send_error(state, id, -32603, message);
                    return;
                }
            };
            let token = Token::new();
            let admission =
                admit_prompt(&mut lock(&state.active), session_id.clone(), token.clone());
            if let Err(error) = admission {
                let message = match error {
                    PromptAdmissionError::SessionBusy => "A message is being answered",
                    PromptAdmissionError::AtCapacity => "ACP prompt capacity reached",
                };
                send_error(state, id, -32603, message);
                return;
            }
            let state = Arc::clone(state);
            std::thread::spawn(move || {
                run_prompt(&state, &session_id, session, id, &text, token);
            });
        }
        _ => {
            if let Some(id) = id {
                send_error(state, id, -32601, format!("Caffeine has no {method}"));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PromptAdmissionError {
    SessionBusy,
    AtCapacity,
}

fn admit_prompt(
    active: &mut HashMap<String, Token>,
    session_id: String,
    token: Token,
) -> Result<(), PromptAdmissionError> {
    if active.contains_key(&session_id) {
        return Err(PromptAdmissionError::SessionBusy);
    }
    if active.len() >= MAX_ACTIVE_PROMPTS {
        return Err(PromptAdmissionError::AtCapacity);
    }
    active.insert(session_id, token);
    Ok(())
}

fn current_cwd(params: &Value) -> Result<PathBuf, String> {
    match params.get("cwd").and_then(Value::as_str) {
        Some(cwd) => {
            let path = PathBuf::from(cwd);
            if !path.is_absolute() {
                return Err("cwd must be an absolute path".to_owned());
            }
            if !path.is_dir() {
                return Err(format!("cwd is not a directory: {cwd}"));
            }
            Ok(path)
        }
        None => std::env::current_dir().map_err(|error| error.to_string()),
    }
}

fn build_session(
    state: &AcpState,
    params: &Value,
    resume: Option<&str>,
) -> Result<(String, Vec<Value>), String> {
    let cwd = current_cwd(params)?;
    let chat = match resume {
        Some(id) => Chat::open(&state.paths.state_home, id)?,
        None => Chat::create(&state.paths.state_home, &cwd)?,
    };
    let mut snapshot = load_snapshot(&cwd, None).map_err(|error| error.message)?;
    crate::config::merge(&mut snapshot.settings, &chat.settings);
    let session_id = chat.id.clone();
    let options = model_options(&snapshot);
    lock(&state.sessions).insert(
        session_id.clone(),
        Arc::new(Mutex::new(Session {
            chat,
            snapshot,
            cwd,
        })),
    );
    Ok((session_id, options))
}

fn new_session(state: &AcpState, params: &Value) -> Result<(String, Vec<Value>), String> {
    build_session(state, params, None)
}

fn resume_session(state: &AcpState, params: &Value) -> Result<(String, Vec<Value>), String> {
    let id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| "`sessionId` must be a string".to_owned())?;
    if let Some(session) = lock(&state.sessions).get(id).cloned() {
        let session = lock(&session);
        return Ok((id.to_owned(), model_options(&session.snapshot)));
    }
    build_session(state, params, Some(id))
}

fn model_options(snapshot: &Snapshot) -> Vec<Value> {
    let provider = snapshot
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let model = snapshot
        .settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let current = if provider.is_empty() || model.is_empty() {
        String::new()
    } else {
        format!("{provider}/{model}")
    };
    let choices = if current.is_empty() {
        Vec::new()
    } else {
        vec![json!({"value":current,"name":current})]
    };
    vec![json!({
        "id":"model",
        "name":"Model",
        "category":"model",
        "type":"select",
        "currentValue":current,
        "options":choices
    })]
}

fn set_config_option(state: &AcpState, params: &Value) -> Result<Vec<Value>, String> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| "`sessionId` must be a string".to_owned())?;
    let config_id = params
        .get("configId")
        .and_then(Value::as_str)
        .ok_or_else(|| "`configId` must be a string".to_owned())?;
    if config_id != "model" {
        return Err("Only the `model` config option is supported".to_owned());
    }
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| "`value` must be a string".to_owned())?;
    let (provider, model) = value
        .split_once('/')
        .filter(|(provider, model)| !provider.is_empty() && !model.is_empty())
        .ok_or_else(|| "The model is set as <provider>/<model id>".to_owned())?;
    let session = lock(&state.sessions)
        .get(session_id)
        .cloned()
        .ok_or_else(|| format!("No session for {session_id}"))?;
    let mut session = lock(&session);
    let known = session
        .snapshot
        .settings
        .get("providers")
        .and_then(Value::as_object)
        .is_some_and(|providers| providers.contains_key(provider));
    if !known {
        return Err(format!("Unknown provider: {provider}"));
    }
    let prepared = crate::selection::prepare(
        &session.snapshot.settings,
        &["provider".to_owned(), provider.to_owned()],
    )
    .map_err(selection_message)?;
    if let Some(updates) = prepared.and_then(|prepared| prepared.updates) {
        crate::config::merge(&mut session.snapshot.settings, &updates);
    }
    let prepared = crate::selection::prepare(
        &session.snapshot.settings,
        &["model".to_owned(), model.to_owned()],
    )
    .map_err(selection_message)?;
    if let Some(updates) = prepared.and_then(|prepared| prepared.updates) {
        crate::config::merge(&mut session.snapshot.settings, &updates);
    }
    let options = model_options(&session.snapshot);
    // Validate that the selected provider has its credential before accepting the change.
    Runtime::from_snapshot(session.snapshot.clone(), &session.cwd)
        .map_err(|error| error.message)?;
    Ok(options)
}

fn selection_message(error: crate::selection::SelectionError) -> String {
    match error {
        crate::selection::SelectionError::InvalidArguments(message) => message.to_owned(),
        crate::selection::SelectionError::EmptySelection => {
            "selection must not be empty".to_owned()
        }
        crate::selection::SelectionError::ProviderNotSelected => "No provider is set".to_owned(),
        crate::selection::SelectionError::UnknownProvider(name) => {
            format!("Unknown provider: {name}")
        }
        crate::selection::SelectionError::ProviderConfiguration(error) => error,
    }
}

fn prompt_text(params: &Value) -> Result<String, String> {
    let blocks = params
        .get("prompt")
        .and_then(Value::as_array)
        .ok_or_else(|| "`prompt` must be an array".to_owned())?;
    let mut parts = Vec::new();
    for block in blocks {
        if let Some(text) = block.get("text").and_then(Value::as_str) {
            parts.push(text.to_owned());
        } else if let Some(uri) = block.get("uri").and_then(Value::as_str) {
            parts.push(uri.to_owned());
        } else {
            return Err("Each prompt block needs text or uri".to_owned());
        }
    }
    let text = parts.join("\n").trim().to_owned();
    if text.is_empty() {
        return Err("The prompt is empty".to_owned());
    }
    Ok(text)
}

fn run_prompt(
    state: &AcpState,
    session_id: &str,
    session: Arc<Mutex<Session>>,
    request_id: Value,
    text: &str,
    token: Token,
) {
    let mut session = lock(&session);
    if text.starts_with('/') {
        let output = handle_slash(&mut session, text);
        if !output.is_empty() {
            send_update(
                state,
                session_id,
                json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":output}}),
            );
        }
        lock(&state.active).remove(session_id);
        send_result(state, request_id, json!({"stopReason":"end_turn"}));
        return;
    }
    let runtime = match Runtime::from_snapshot(session.snapshot.clone(), &session.cwd) {
        Ok(runtime) => runtime,
        Err(error) => {
            lock(&state.active).remove(session_id);
            send_error(state, request_id, -32603, error.message);
            return;
        }
    };
    let result = runtime.turn(&mut session.chat.messages, text, false, &token, |event| {
        match &event {
            TurnEvent::TextDelta(chunk) => {
                send_update(
                    state,
                    session_id,
                    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":chunk}}),
                );
            }
            TurnEvent::ToolStart { id, name } => {
                send_update(
                    state,
                    session_id,
                    json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":id,
                        "title":name,
                        "status":"in_progress"
                    }),
                );
            }
            TurnEvent::ToolResult { id, result, .. } => {
                let failed = result.starts_with("Error:");
                send_update(
                    state,
                    session_id,
                    json!({
                        "sessionUpdate":"tool_call_update",
                        "toolCallId":id,
                        "title":"terminal",
                        "status": if failed {"failed"} else {"completed"}
                    }),
                );
            }
            TurnEvent::Completed { .. } => {}
        }
    });
    if let Ok(turn) = &result {
        session
            .chat
            .record_turn(&turn.provider, &turn.model, &turn.usage);
    }
    if let Err(error) = session.chat.save() {
        lock(&state.active).remove(session_id);
        send_error(state, request_id, -32603, error);
        return;
    }
    lock(&state.active).remove(session_id);
    match result {
        Ok(_) => send_result(state, request_id, json!({"stopReason":"end_turn"})),
        Err(error) if error.code == "cancelled" => {
            send_result(state, request_id, json!({"stopReason":"cancelled"}))
        }
        Err(error) => send_error(state, request_id, -32603, error.message),
    }
}

fn handle_slash(session: &mut Session, text: &str) -> String {
    let rest = text.trim_start_matches('/');
    let (command, args) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(command, args)| (command, args.trim()));
    match command {
        "exit" | "quit" => String::new(),
        "help" => crate::commands::render(false).unwrap_or_default(),
        "title" => {
            if args.is_empty() {
                format!("{}\n", session.chat.title().unwrap_or("Untitled"))
            } else {
                session.chat.set_title(Some(args));
                match session.chat.save() {
                    Ok(()) => format!("{args}\n"),
                    Err(error) => format!("Error[chat_save_error]: {error}\n"),
                }
            }
        }
        "cwd" => format!("{}\n", session.cwd.display()),
        _ => format!("unknown command: /{command}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_active_prompt_workers_and_rejects_duplicate_sessions() {
        let mut active = HashMap::new();
        for index in 0..MAX_ACTIVE_PROMPTS {
            admit_prompt(&mut active, index.to_string(), Token::new()).unwrap();
        }
        assert_eq!(
            admit_prompt(&mut active, "0".to_owned(), Token::new()),
            Err(PromptAdmissionError::SessionBusy)
        );
        assert_eq!(
            admit_prompt(&mut active, "overflow".to_owned(), Token::new()),
            Err(PromptAdmissionError::AtCapacity)
        );
        assert_eq!(active.len(), MAX_ACTIVE_PROMPTS);
    }
}
