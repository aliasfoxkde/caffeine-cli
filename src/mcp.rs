use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const FRAME_LIMIT: usize = 1024 * 1024;
const OUTPUT_LIMIT: usize = 2 * 1024 * 1024;
const MAX_ACTIVE_REQUESTS: usize = 8;

#[derive(Default)]
struct ServerState {
    initialize_seen: bool,
    initialized: bool,
}

struct ActiveRequest {
    token: crate::cancel::Token,
    cancelled: Arc<AtomicBool>,
}

pub fn run() -> std::process::ExitCode {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let state = Arc::new(Mutex::new(ServerState::default()));
    let active: Arc<Mutex<HashMap<String, ActiveRequest>>> = Arc::new(Mutex::new(HashMap::new()));
    let mut workers: Vec<thread::JoinHandle<()>> = Vec::new();
    loop {
        workers.retain(|worker| !worker.is_finished());
        let frame = match read_frame(&mut input) {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(FrameError::TooLarge) => {
                if write_response(
                    &mut io::stdout().lock(),
                    error_response(Value::Null, -32600, "request exceeds the 1 MiB limit"),
                )
                .is_err()
                {
                    return std::process::ExitCode::FAILURE;
                }
                continue;
            }
            Err(FrameError::Io(error)) => {
                eprintln!("MCP input error: {error}");
                return std::process::ExitCode::FAILURE;
            }
        };
        let request: Value = match serde_json::from_slice(&frame) {
            Ok(request) => request,
            Err(_) => {
                if write_response(
                    &mut io::stdout().lock(),
                    error_response(Value::Null, -32700, "invalid JSON"),
                )
                .is_err()
                {
                    return std::process::ExitCode::FAILURE;
                }
                continue;
            }
        };
        if request.get("method").and_then(Value::as_str) == Some("notifications/cancelled") {
            if let Some(request_id) = request.pointer("/params/requestId") {
                let key = request_id_key(request_id);
                if let Some(entry) = lock(&active).get(&key) {
                    entry.token.request();
                    entry.cancelled.store(true, Ordering::SeqCst);
                }
            }
            continue;
        }
        if spawns_worker(&request) {
            let id = request.get("id").cloned().unwrap_or(Value::Null);
            let key = request_id_key(&id);
            let token = crate::cancel::Token::new();
            let cancelled = Arc::new(AtomicBool::new(false));
            let admission = admit_request(
                &mut lock(&active),
                key.clone(),
                ActiveRequest {
                    token: token.clone(),
                    cancelled: cancelled.clone(),
                },
            );
            if let Err(error) = admission {
                let (code, message) = match error {
                    AdmissionError::DuplicateId => (-32600, "request id is already active"),
                    AdmissionError::AtCapacity => (-32000, "MCP request capacity reached"),
                };
                if write_response(&mut io::stdout().lock(), error_response(id, code, message))
                    .is_err()
                {
                    return std::process::ExitCode::FAILURE;
                }
                continue;
            }
            let state = Arc::clone(&state);
            let active = Arc::clone(&active);
            workers.push(thread::spawn(move || {
                let result = handle_request(&request, &state, &token);
                lock(&active).remove(&key);
                if cancelled.load(Ordering::SeqCst) {
                    return;
                }
                if let RequestResult::Response(response) = result {
                    let _ = write_response(&mut io::stdout().lock(), response);
                }
            }));
            continue;
        }
        if let RequestResult::Response(response) =
            handle_request(&request, &state, &crate::cancel::Token::new())
            && write_response(&mut io::stdout().lock(), response).is_err()
        {
            return std::process::ExitCode::FAILURE;
        }
    }
    for worker in workers {
        let _ = worker.join();
    }
    std::process::ExitCode::SUCCESS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AdmissionError {
    DuplicateId,
    AtCapacity,
}

fn admit_request(
    active: &mut HashMap<String, ActiveRequest>,
    key: String,
    request: ActiveRequest,
) -> Result<(), AdmissionError> {
    if active.contains_key(&key) {
        return Err(AdmissionError::DuplicateId);
    }
    if active.len() >= MAX_ACTIVE_REQUESTS {
        return Err(AdmissionError::AtCapacity);
    }
    active.insert(key, request);
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn request_id_key(id: &Value) -> String {
    serde_json::to_string(id).unwrap_or_else(|_| "null".to_owned())
}

fn spawns_worker(request: &Value) -> bool {
    request.get("id").is_some()
        && request.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && request.get("method").and_then(Value::as_str) == Some("tools/call")
        && matches!(
            request.pointer("/params/name").and_then(Value::as_str),
            Some("caffeine_ask" | "caffeine_models")
        )
}

#[derive(Debug)]
enum FrameError {
    TooLarge,
    Io(io::Error),
}

fn read_frame<R: BufRead>(reader: &mut R) -> Result<Option<Vec<u8>>, FrameError> {
    let mut frame = Vec::with_capacity(4096);
    loop {
        let available = reader.fill_buf().map_err(FrameError::Io)?;
        if available.is_empty() {
            return if frame.is_empty() {
                Ok(None)
            } else {
                Ok(Some(frame))
            };
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let count = newline.map_or(available.len(), |index| index + 1);
        if frame.len().saturating_add(count) > FRAME_LIMIT {
            reader.consume(count);
            if newline.is_none() {
                loop {
                    let available = reader.fill_buf().map_err(FrameError::Io)?;
                    if available.is_empty() {
                        break;
                    }
                    let newline = available.iter().position(|byte| *byte == b'\n');
                    let count = newline.map_or(available.len(), |index| index + 1);
                    reader.consume(count);
                    if newline.is_some() {
                        break;
                    }
                }
            }
            return Err(FrameError::TooLarge);
        }
        frame.extend_from_slice(&available[..count]);
        reader.consume(count);
        if newline.is_some() {
            break;
        }
    }
    if frame.last() == Some(&b'\n') {
        frame.pop();
    }
    if frame.last() == Some(&b'\r') {
        frame.pop();
    }
    Ok(Some(frame))
}

enum RequestResult {
    Response(Value),
    Notification,
}

fn handle_request(
    request: &Value,
    state: &Arc<Mutex<ServerState>>,
    cancel: &crate::cancel::Token,
) -> RequestResult {
    let Some(object) = request.as_object() else {
        return RequestResult::Response(error_response(
            Value::Null,
            -32600,
            "request must be an object",
        ));
    };
    let id = object.get("id").cloned();
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return RequestResult::Response(error_response(
            id.unwrap_or(Value::Null),
            -32600,
            "jsonrpc must be 2.0",
        ));
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return RequestResult::Response(error_response(
            id.unwrap_or(Value::Null),
            -32600,
            "method must be a string",
        ));
    };
    let Some(id) = id else {
        if method == "notifications/initialized" {
            let mut state = lock(state);
            if state.initialize_seen {
                state.initialized = true;
            }
        }
        return RequestResult::Notification;
    };
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));
    let protocol_version = params
        .get("_meta")
        .and_then(|meta| meta.get("io.modelcontextprotocol/protocolVersion"))
        .and_then(Value::as_str);
    if method == "server/discover" {
        return RequestResult::Response(json!({
            "jsonrpc":"2.0", "id":id, "result":{
                "cacheScope":"public",
                "capabilities":{"tools":{}},
                "resultType":"complete",
                "supportedVersions":["2026-07-28","2025-11-25","2025-06-18","2025-03-26","2024-11-05"],
                "ttlMs":300000,
                "_meta":server_info_meta()
            }
        }));
    }
    let modern = protocol_version == Some("2026-07-28");
    if protocol_version.is_some_and(|version| !matches!(version, "2026-07-28" | "2025-11-25")) {
        return RequestResult::Response(error_response(
            id,
            -32022,
            "unsupported MCP protocol version",
        ));
    }
    if method == "initialize" {
        let mut state = lock(state);
        if state.initialize_seen {
            return RequestResult::Response(error_response(
                id,
                -32600,
                "initialize may only be called once",
            ));
        }
        state.initialize_seen = true;
    } else if !modern && method != "ping" && !lock(state).initialized {
        return RequestResult::Response(error_response(id, -32002, "server is not initialized"));
    }
    let result = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            let protocol_version = match requested {
                "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25" => requested,
                _ => "2024-11-05",
            };
            json!({"protocolVersion":protocol_version,"capabilities":{"tools":{}},"serverInfo":{"name":"caffeine","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" if modern => json!({"resultType":"complete","_meta":server_info_meta()}),
        "ping" => json!({}),
        "tools/list" => {
            if modern {
                json!({"tools":tools(),"resultType":"complete","cacheScope":"public","ttlMs":300000,"_meta":server_info_meta()})
            } else {
                json!({"tools":tools()})
            }
        }
        "tools/call" => match call_tool(&params, cancel) {
            Ok(mut result) => {
                if modern {
                    result["resultType"] = json!("complete");
                    result["_meta"] = server_info_meta();
                }
                result
            }
            Err(message) => return RequestResult::Response(error_response(id, -32602, &message)),
        },
        _ => return RequestResult::Response(error_response(id, -32601, "method not found")),
    };
    RequestResult::Response(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn server_info_meta() -> Value {
    json!({"io.modelcontextprotocol/serverInfo":{"name":"caffeine","version":env!("CARGO_PKG_VERSION")}})
}

fn tools() -> Value {
    json!([
        {"name":"caffeine_status","description":"Report supported native capabilities without network access.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"caffeine_models","description":"List models from the configured OpenAI-compatible provider.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"caffeine_ask","description":"Ask the configured model. Local shell execution is disabled for MCP calls.","inputSchema":{"type":"object","properties":{"prompt":{"type":"string","minLength":1,"maxLength":1048576}},"required":["prompt"],"additionalProperties":false}}
    ])
}

fn call_tool(params: &Value, cancel: &crate::cancel::Token) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or("tools/call requires a tool name")?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    match name {
        "caffeine_status" if empty_args(&arguments) => {
            let result = crate::commands::status_value();
            Ok(tool_result(result.to_string(), Some(result)))
        }
        "caffeine_models" if empty_args(&arguments) => Ok(match models() {
            Ok(result) => result,
            Err(message) => tool_error(message),
        }),
        "caffeine_ask" => {
            let prompt = arguments
                .get("prompt")
                .and_then(Value::as_str)
                .ok_or("caffeine_ask requires a string prompt")?;
            if prompt.is_empty() || prompt.len() > FRAME_LIMIT {
                return Err("prompt must contain 1 byte to 1 MiB".to_owned());
            }
            Ok(match ask(prompt, cancel) {
                Ok(result) => result,
                Err(message) if message.contains("restart this command with `--tools`") => tool_error(
                    "provider requested local shell access; MCP calls do not authorize tool execution".to_owned(),
                ),
                Err(message) => tool_error(message),
            })
        }
        "caffeine_status" | "caffeine_models" => Err(format!("{name} does not accept arguments")),
        other => Err(format!("unknown tool: {other}")),
    }
}

fn empty_args(arguments: &Value) -> bool {
    arguments
        .as_object()
        .is_some_and(|arguments| arguments.is_empty())
}

fn models() -> Result<Value, String> {
    let snapshot = load_snapshot()?;
    let settings = Value::Object(snapshot.settings.clone());
    let provider = crate::provider::current(&settings).map_err(|error| error.message)?;
    require_credential(&provider, &snapshot)?;
    let models = provider
        .models(&snapshot.environment)
        .map_err(|error| error.message)?;
    let result = json!({"provider":provider.name,"models":models});
    Ok(tool_result(result.to_string(), Some(result)))
}

fn ask(prompt: &str, cancel: &crate::cancel::Token) -> Result<Value, String> {
    let snapshot = load_snapshot()?;
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let system_prompt = crate::agent::system_prompt(&snapshot, &cwd)?;
    let settings = Value::Object(snapshot.settings.clone());
    let (provider, model) = crate::provider::selected(&settings).map_err(|error| error.message)?;
    require_credential(&provider, &snapshot)?;
    let mut messages = Vec::new();
    let mut text = String::new();
    let mut metadata = Value::Null;
    let mut too_large = false;
    crate::agent::run_turn(
        crate::agent::TurnRequest {
            provider: &provider,
            model: &model,
            snapshot: &snapshot,
            system_prompt,
            input: prompt,
            messages: &mut messages,
            allow_tools: false,
            cancel,
        },
        |event| match event {
            crate::agent::TurnEvent::TextDelta(delta) => {
                if text.len().saturating_add(delta.len()) > OUTPUT_LIMIT {
                    too_large = true;
                } else if !too_large {
                    text.push_str(&delta);
                }
            }
            crate::agent::TurnEvent::Completed {
                provider,
                model,
                usage,
            } => {
                metadata = json!({"provider":provider,"model":model,"usage":usage});
            }
            crate::agent::TurnEvent::ToolStart { .. }
            | crate::agent::TurnEvent::ToolResult { .. } => {}
        },
    )
    .map_err(|error| error.message)?;
    if too_large {
        return Err("native answer exceeded the 2 MiB output limit".to_owned());
    }
    Ok(tool_result(text, Some(metadata)))
}

fn load_snapshot() -> Result<crate::config::Snapshot, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let paths = crate::paths::Paths::from_environment(crate::paths::install_root())?;
    let roots = paths.roots(&cwd, &paths.trust_answers(), false)?;
    let mut snapshot = crate::config::load(&roots)?;
    snapshot.environment.extend(
        std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?))),
    );
    Ok(snapshot)
}

fn require_credential(
    provider: &crate::provider::Provider,
    snapshot: &crate::config::Snapshot,
) -> Result<(), String> {
    if let Some(variable) = provider
        .key
        .strip_prefix('$')
        .filter(|name| snapshot.environment.get(*name).is_none_or(String::is_empty))
    {
        return Err(format!(
            "set the configured provider credential variable `{variable}`"
        ));
    }
    Ok(())
}

fn tool_result(text: String, structured: Option<Value>) -> Value {
    let mut result = json!({"content":[{"type":"text","text":text}],"isError":false});
    if let Some(structured) = structured {
        result["structuredContent"] = structured;
    }
    result
}

fn tool_error(message: String) -> Value {
    json!({"content":[{"type":"text","text":message}],"isError":true})
}

fn error_response(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn write_response<W: Write>(writer: &mut W, response: Value) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, &response)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn active_request() -> ActiveRequest {
        ActiveRequest {
            token: crate::cancel::Token::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn bounds_active_workers_and_rejects_duplicate_ids() {
        let mut active = HashMap::new();
        for index in 0..MAX_ACTIVE_REQUESTS {
            admit_request(&mut active, index.to_string(), active_request()).unwrap();
        }
        assert_eq!(
            admit_request(&mut active, "0".to_owned(), active_request()),
            Err(AdmissionError::DuplicateId)
        );
        assert_eq!(
            admit_request(&mut active, "overflow".to_owned(), active_request()),
            Err(AdmissionError::AtCapacity)
        );
        assert_eq!(active.len(), MAX_ACTIVE_REQUESTS);
    }

    #[test]
    fn reads_multiple_bounded_jsonrpc_frames() {
        let mut input =
            Cursor::new(b"{\"jsonrpc\":\"2.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}\n");
        assert_eq!(
            read_frame(&mut input).unwrap(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":1}".to_vec())
        );
        assert_eq!(
            read_frame(&mut input).unwrap(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":2}".to_vec())
        );
        assert_eq!(read_frame(&mut input).unwrap(), None);
    }

    #[test]
    fn rejects_oversized_frame_and_recovers_at_the_next_boundary() {
        let mut bytes = vec![b'x'; FRAME_LIMIT + 8];
        bytes.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"id\":3}\n");
        let mut input = std::io::Cursor::new(bytes);
        assert!(matches!(read_frame(&mut input), Err(FrameError::TooLarge)));
        assert_eq!(
            read_frame(&mut input).unwrap(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":3}".to_vec())
        );
    }

    #[test]
    fn advertises_only_non_shell_tools_and_rejects_unknown_tools() {
        assert_eq!(tools().as_array().unwrap().len(), 3);
        assert!(
            call_tool(
                &json!({"name":"terminal","arguments":{"command":"id"}}),
                &crate::cancel::Token::new()
            )
            .is_err()
        );
    }
}
