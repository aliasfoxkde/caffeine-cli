use crate::chat_store::Chat;
use crate::chat_store::ChatInfo;
use crate::runtime::{Runtime, RuntimeError, load_snapshot};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;

struct ApiState {
    token: String,
    allow_tools: bool,
    cwd: std::path::PathBuf,
    paths: crate::paths::Paths,
    connections: Arc<AtomicUsize>,
    active_sessions: Mutex<HashMap<String, crate::cancel::Token>>,
    active_stateless: Mutex<HashMap<String, crate::cancel::Token>>,
}

struct ActiveSessionTurn<'a> {
    active_sessions: &'a Mutex<HashMap<String, crate::cancel::Token>>,
    id: String,
}

impl<'a> ActiveSessionTurn<'a> {
    fn register(
        active_sessions: &'a Mutex<HashMap<String, crate::cancel::Token>>,
        id: &str,
        cancel: crate::cancel::Token,
    ) -> Result<Self, RuntimeError> {
        let mut active = active_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.contains_key(id) {
            return Err(RuntimeError::new(
                "session_busy",
                "session already has an active turn",
            ));
        }
        active.insert(id.to_owned(), cancel);
        Ok(Self {
            active_sessions,
            id: id.to_owned(),
        })
    }
}

impl Drop for ActiveSessionTurn<'_> {
    fn drop(&mut self) {
        self.active_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}

struct ActiveStatelessTurn<'a> {
    active: &'a Mutex<HashMap<String, crate::cancel::Token>>,
    id: String,
}

impl<'a> ActiveStatelessTurn<'a> {
    fn register(
        active: &'a Mutex<HashMap<String, crate::cancel::Token>>,
        id: &str,
        cancel: crate::cancel::Token,
    ) -> Result<Self, RuntimeError> {
        let mut turns = active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if turns.contains_key(id) {
            return Err(RuntimeError::new(
                "request_busy",
                "request ID already has an active turn",
            ));
        }
        turns.insert(id.to_owned(), cancel);
        Ok(Self {
            active,
            id: id.to_owned(),
        })
    }
}

impl Drop for ActiveStatelessTurn<'_> {
    fn drop(&mut self) {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}

struct ConnectionPermit(Arc<AtomicUsize>);

impl ConnectionPermit {
    fn acquire(connections: &Arc<AtomicUsize>) -> Option<Self> {
        let mut current = connections.load(Ordering::Acquire);
        loop {
            if current >= MAX_CONNECTIONS {
                return None;
            }
            match connections.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self(Arc::clone(connections))),
                Err(observed) => current = observed,
            }
        }
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct DisconnectWatcher {
    stop: Arc<std::sync::atomic::AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DisconnectWatcher {
    fn start(stream: &TcpStream, cancel: crate::cancel::Token) -> io::Result<Self> {
        let probe = stream.try_clone()?;
        probe.set_read_timeout(Some(Duration::from_millis(100)))?;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker = std::thread::Builder::new()
            .name("caffeine-api-disconnect".to_owned())
            .spawn(move || {
                let mut byte = [0u8; 1];
                while !worker_stop.load(Ordering::Acquire) {
                    match probe.peek(&mut byte) {
                        Ok(0) => {
                            cancel.request();
                            break;
                        }
                        Ok(_) => std::thread::sleep(Duration::from_millis(50)),
                        Err(error)
                            if matches!(
                                error.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => {
                            cancel.request();
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for DisconnectWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Debug)]
struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

#[derive(Debug)]
enum RequestError {
    TooLarge(usize),
    BadRequest(String),
    Io,
}

pub fn run(port: u16, allow_tools: bool) -> ExitCode {
    let (token, generated) = match std::env::var("CAFFEINE_API_TOKEN") {
        Ok(token) if !token.is_empty() => (token, false),
        Ok(_) => {
            eprintln!("Error[config_error]: CAFFEINE_API_TOKEN must not be empty");
            return ExitCode::FAILURE;
        }
        Err(_) => match generate_token() {
            Ok(token) => (token, true),
            Err(error) => {
                eprintln!("Error[config_error]: could not generate an API token: {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    if token.len() < 16 {
        eprintln!("Error[config_error]: CAFFEINE_API_TOKEN must contain at least 16 characters");
        return ExitCode::FAILURE;
    }
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            eprintln!("Error[runtime_error]: {error}");
            return ExitCode::FAILURE;
        }
    };
    let paths = match crate::paths::Paths::from_environment(crate::paths::install_root()) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("Error[config_error]: {error}");
            return ExitCode::FAILURE;
        }
    };
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("Error[api_bind_error]: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = listener.set_nonblocking(true) {
        eprintln!("Error[api_bind_error]: could not configure API listener: {error}");
        return ExitCode::FAILURE;
    }
    let address = match listener.local_addr() {
        Ok(address) => address,
        Err(error) => {
            eprintln!("Error[api_bind_error]: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("Caffeine API: http://{address}");
    if generated {
        eprintln!("Caffeine API token: {token}");
    }
    let _ = io::stdout().flush();
    let state = Arc::new(ApiState {
        token,
        allow_tools,
        cwd,
        paths,
        connections: Arc::new(AtomicUsize::new(0)),
        active_sessions: Mutex::new(HashMap::new()),
        active_stateless: Mutex::new(HashMap::new()),
    });
    let mut workers = Vec::<JoinHandle<()>>::new();
    while !crate::cancel::requested() {
        let mut index = 0;
        while index < workers.len() {
            if workers[index].is_finished() {
                let worker = workers.swap_remove(index);
                let _ = worker.join();
            } else {
                index += 1;
            }
        }
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                eprintln!("Error[api_accept_error]: {error}");
                return ExitCode::FAILURE;
            }
        };
        let Some(permit) = ConnectionPermit::acquire(&state.connections) else {
            let mut stream = stream;
            let _ = send_error(
                &mut stream,
                503,
                "server_busy",
                "too many concurrent API requests",
            );
            continue;
        };
        let state = Arc::clone(&state);
        let spawn = std::thread::Builder::new().spawn(move || {
            let _permit = permit;
            handle_connection(stream, &state);
        });
        match spawn {
            Ok(worker) => workers.push(worker),
            Err(error) => eprintln!("API request worker could not start: {error}"),
        }
    }
    for worker in workers {
        let _ = worker.join();
    }
    ExitCode::SUCCESS
}

fn generate_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)?;
    let mut token = String::with_capacity(64);
    for byte in bytes {
        token.push_str(&format!("{byte:02x}"));
    }
    Ok(token)
}

fn handle_connection(mut stream: TcpStream, state: &ApiState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let request = {
        let mut reader = BufReader::new(&mut stream);
        match read_request(&mut reader) {
            Ok(request) => request,
            Err(RequestError::TooLarge(limit)) => {
                let _ = send_error(
                    &mut stream,
                    413,
                    "request_too_large",
                    &format!("request exceeds the {limit}-byte limit"),
                );
                return;
            }
            Err(RequestError::BadRequest(message)) => {
                let _ = send_error(&mut stream, 400, "invalid_request", &message);
                return;
            }
            Err(RequestError::Io) => return,
        }
    };
    if !authorized(&request, &state.token) {
        let _ = send_error(
            &mut stream,
            401,
            "unauthorized",
            "missing or invalid bearer token",
        );
        return;
    }
    let cancel = crate::cancel::Token::new();
    let watches_disconnect = request.method == "POST"
        && (request.path == "/v1/turn"
            || (request.path.starts_with("/v1/turns/") && !request.path.ends_with("/cancel"))
            || (request.path.starts_with("/v1/sessions/") && request.path.ends_with("/turns")));
    let _watcher = if watches_disconnect {
        match DisconnectWatcher::start(&stream, cancel.clone()) {
            Ok(watcher) => Some(watcher),
            Err(error) => {
                eprintln!("API cancellation monitor could not start: {error}");
                let _ = send_error(
                    &mut stream,
                    503,
                    "cancellation_unavailable",
                    "could not monitor API client connection",
                );
                return;
            }
        }
    } else {
        None
    };
    let (status, response) = route(&request, state, &cancel);
    let _ = send_json(&mut stream, status, &response);
}

fn authorized(request: &Request, token: &str) -> bool {
    let Some(value) = request.headers.get("authorization") else {
        return false;
    };
    let Some(presented) = value.strip_prefix("Bearer ") else {
        return false;
    };
    constant_time_eq(presented.as_bytes(), token.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

fn read_line_limited<R: BufRead>(
    reader: &mut R,
    limit: usize,
) -> Result<Option<Vec<u8>>, RequestError> {
    let mut output = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|_| RequestError::Io)?;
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
            return Err(RequestError::TooLarge(limit));
        }
        output.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(Some(output));
        }
    }
}

fn read_request<R: BufRead>(reader: &mut R) -> Result<Request, RequestError> {
    let line = read_line_limited(reader, HEADER_LIMIT)?
        .ok_or_else(|| RequestError::BadRequest("empty request".to_owned()))?;
    let line = std::str::from_utf8(&line)
        .map_err(|_| RequestError::BadRequest("request line is not UTF-8".to_owned()))?
        .trim_end_matches(['\r', '\n']);
    let mut parts = line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| RequestError::BadRequest("missing method".to_owned()))?
        .to_owned();
    let path = parts
        .next()
        .ok_or_else(|| RequestError::BadRequest("missing path".to_owned()))?
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    let version = parts
        .next()
        .ok_or_else(|| RequestError::BadRequest("missing HTTP version".to_owned()))?;
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || parts.next().is_some() {
        return Err(RequestError::BadRequest(
            "unsupported HTTP request line".to_owned(),
        ));
    }
    let mut headers = HashMap::new();
    let mut header_bytes = line.len() + 2;
    loop {
        let line = read_line_limited(reader, HEADER_LIMIT)?
            .ok_or_else(|| RequestError::BadRequest("incomplete headers".to_owned()))?;
        header_bytes += line.len();
        if header_bytes > HEADER_LIMIT {
            return Err(RequestError::TooLarge(HEADER_LIMIT));
        }
        let line = std::str::from_utf8(&line)
            .map_err(|_| RequestError::BadRequest("header is not UTF-8".to_owned()))?;
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(RequestError::BadRequest("malformed header".to_owned()));
        };
        if name.is_empty()
            || name
                .bytes()
                .any(|byte| !byte.is_ascii_alphanumeric() && !b"!#$%&'*+-.^_`|~".contains(&byte))
        {
            return Err(RequestError::BadRequest("invalid header name".to_owned()));
        }
        let name = name.to_ascii_lowercase();
        if headers.insert(name, value.trim().to_owned()).is_some() {
            return Err(RequestError::BadRequest("duplicate header".to_owned()));
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Err(RequestError::BadRequest(
            "Transfer-Encoding is unsupported".to_owned(),
        ));
    }
    let length = match headers.get("content-length") {
        Some(value) => value
            .parse::<usize>()
            .map_err(|_| RequestError::BadRequest("invalid Content-Length".to_owned()))?,
        None => 0,
    };
    if length > BODY_LIMIT {
        return Err(RequestError::TooLarge(BODY_LIMIT));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            RequestError::BadRequest("request body ended early".to_owned())
        } else {
            RequestError::Io
        }
    })?;
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

fn send_json(stream: &mut TcpStream, status: u16, value: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(value).map_err(io::Error::other)?;
    let reason = match status {
        200 => "OK",
        201 => "Created",
        409 => "Conflict",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Bad Request",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)?;
    stream.flush()
}

fn send_error(stream: &mut TcpStream, status: u16, code: &str, message: &str) -> io::Result<()> {
    send_json(
        stream,
        status,
        &json!({"error":{"code":code,"message":message,"retryable":false}}),
    )
}

fn route(request: &Request, state: &ApiState, cancel: &crate::cancel::Token) -> (u16, Value) {
    let parts: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), parts.as_slice()) {
        ("GET", ["v1", "status"]) => (200, crate::commands::status_value()),
        ("GET", ["v1", "models"]) => runtime_response(|| {
            let runtime = Runtime::load(&state.cwd, None)?;
            let models = runtime.models()?;
            Ok(json!({"provider":runtime.provider.name,"models":models}))
        }),
        ("POST", ["v1", "turn"]) => match parse_turn_body(&request.body, state.allow_tools) {
            Ok((text, tools)) => runtime_response(|| {
                let runtime = Runtime::load(&state.cwd, None)?;
                run_stateless_turn(&runtime, &text, tools, cancel)
            }),
            Err(error) => (error_status(error.code), error_value(&error)),
        },
        ("POST", ["v1", "turns", id]) => {
            if !valid_request_id(id) {
                return (
                    400,
                    error_value(&RuntimeError::new(
                        "invalid_arguments",
                        "request ID must be 1-128 ASCII letters, digits, hyphens, or underscores",
                    )),
                );
            }
            match parse_turn_body(&request.body, state.allow_tools) {
                Ok((text, tools)) => {
                    let active = match ActiveStatelessTurn::register(
                        &state.active_stateless,
                        id,
                        cancel.clone(),
                    ) {
                        Ok(active) => active,
                        Err(error) => return (error_status(error.code), error_value(&error)),
                    };
                    let (status, mut response) = runtime_response(|| {
                        let runtime = Runtime::load(&state.cwd, None)?;
                        run_stateless_turn(&runtime, &text, tools, cancel)
                    });
                    drop(active);
                    if status == 200
                        && let Some(object) = response.as_object_mut()
                    {
                        object.insert("id".to_owned(), Value::String((*id).to_owned()));
                    }
                    (status, response)
                }
                Err(error) => (error_status(error.code), error_value(&error)),
            }
        }
        ("POST", ["v1", "turns", id, "cancel"]) => {
            if !valid_request_id(id) {
                return (
                    400,
                    error_value(&RuntimeError::new(
                        "invalid_arguments",
                        "invalid request ID",
                    )),
                );
            }
            let active = state
                .active_stateless
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match active.get(*id) {
                Some(turn) => {
                    turn.request();
                    (200, json!({"id":id,"cancel_requested":true}))
                }
                None => (
                    409,
                    error_value(&RuntimeError::new(
                        "request_not_running",
                        "request ID has no active stateless turn",
                    )),
                ),
            }
        }
        ("GET", ["v1", "sessions"]) => runtime_response(|| {
            let chats = crate::chat_store::list_chats(&state.paths.state_home)
                .map_err(|message| RuntimeError::new("chat_list_error", message))?;
            let sessions: Vec<Value> = chats.iter().map(chat_info_value).collect();
            Ok(json!({"sessions":sessions}))
        }),
        ("POST", ["v1", "sessions"]) => runtime_response(|| {
            let chat = Chat::create(&state.paths.state_home, &state.cwd)
                .map_err(|message| RuntimeError::new("chat_create_error", message))?;
            Ok(json!({"session":{"id":chat.id,"title":chat.title()}}))
        }),
        ("GET", ["v1", "sessions", id]) => runtime_response(|| {
            let chat = Chat::open(&state.paths.state_home, id).map_err(chat_error)?;
            Ok(json!({
                "id": chat.id,
                "title": chat.title(),
                "messages": chat.messages
            }))
        }),
        ("DELETE", ["v1", "sessions", id]) => runtime_response(|| {
            crate::chat_store::clear_chat(&state.paths.state_home, id).map_err(chat_error)?;
            Ok(json!({"ok":true,"id":id}))
        }),
        ("POST", ["v1", "sessions", id, "turns"]) => {
            match parse_turn_body(&request.body, state.allow_tools) {
                Ok((text, tools)) => {
                    runtime_response(|| run_session_turn(state, id, &text, tools, cancel))
                }
                Err(error) => (error_status(error.code), error_value(&error)),
            }
        }
        ("POST", ["v1", "sessions", id, "cancel"]) => {
            let active = state
                .active_sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match active.get(*id) {
                Some(turn) => {
                    turn.request();
                    (200, json!({"id":id,"cancel_requested":true}))
                }
                None => (
                    409,
                    error_value(&RuntimeError::new(
                        "session_not_running",
                        "session has no active turn to cancel",
                    )),
                ),
            }
        }
        (
            _,
            [
                "v1",
                "status" | "models" | "turn" | "turns" | "sessions",
                ..,
            ],
        ) => (
            405,
            error_value(&RuntimeError::new(
                "method_not_allowed",
                "method is not allowed for this route",
            )),
        ),
        _ => (
            404,
            error_value(&RuntimeError::new("not_found", "unknown API route")),
        ),
    }
}

fn runtime_response(action: impl FnOnce() -> Result<Value, RuntimeError>) -> (u16, Value) {
    match action() {
        Ok(value) => (200, value),
        Err(error) => (error_status(error.code), error_value(&error)),
    }
}

fn error_status(code: &str) -> u16 {
    match code {
        "invalid_arguments" | "invalid_request" => 400,
        "unauthorized" => 401,
        "tool_execution_disabled" => 403,
        "not_found" | "chat_not_found" => 404,
        "method_not_allowed" => 405,
        "cancelled" => 408,
        "session_busy"
        | "session_not_running"
        | "chat_busy"
        | "request_busy"
        | "request_not_running" => 409,
        "provider_retryable" => 503,
        _ => 500,
    }
}

fn valid_request_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn error_value(error: &RuntimeError) -> Value {
    json!({"error":{"code":error.code,"message":error.message,"retryable":error.retryable}})
}

fn chat_error(message: String) -> RuntimeError {
    let code = if message.contains("already open") {
        "chat_busy"
    } else if message.contains("No such file")
        || message.contains("cannot find")
        || message.contains("not found")
    {
        "chat_not_found"
    } else {
        "chat_error"
    };
    RuntimeError::new(code, message)
}

fn parse_turn_body(body: &[u8], allow_tools: bool) -> Result<(String, bool), RuntimeError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|error| RuntimeError::new("invalid_request", error.to_string()))?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| RuntimeError::new("invalid_arguments", "`text` must be a string"))?;
    if text.is_empty() {
        return Err(RuntimeError::new(
            "invalid_arguments",
            "`text` must not be empty",
        ));
    }
    let tools = value.get("tools").and_then(Value::as_bool).unwrap_or(false);
    if tools && !allow_tools {
        return Err(RuntimeError::new(
            "tool_execution_disabled",
            "restart `caffeine serve --allow-tools` to authorize local shell execution",
        ));
    }
    Ok((text.to_owned(), tools))
}

fn run_stateless_turn(
    runtime: &Runtime,
    text: &str,
    tools: bool,
    cancel: &crate::cancel::Token,
) -> Result<Value, RuntimeError> {
    let mut messages = Vec::new();
    let mut full = String::new();
    let mut events = Vec::new();
    let result = runtime.turn(&mut messages, text, tools, cancel, |event| {
        if let crate::agent::TurnEvent::TextDelta(chunk) = &event {
            full.push_str(chunk);
        }
        events.push(turn_event_value(&event));
    })?;
    Ok(json!({
        "text": full,
        "provider": result.provider,
        "model": result.model,
        "usage": result.usage,
        "events": events
    }))
}

fn run_session_turn(
    state: &ApiState,
    id: &str,
    text: &str,
    tools: bool,
    cancel: &crate::cancel::Token,
) -> Result<Value, RuntimeError> {
    let _active_turn = ActiveSessionTurn::register(&state.active_sessions, id, cancel.clone())?;
    let mut chat = Chat::open(&state.paths.state_home, id).map_err(chat_error)?;
    let mut snapshot = load_snapshot(&state.cwd, None)?;
    crate::config::merge(&mut snapshot.settings, &chat.settings);
    let runtime = Runtime::from_snapshot(snapshot, &state.cwd)?;
    let mut full = String::new();
    let mut events = Vec::new();
    let result = runtime.turn(&mut chat.messages, text, tools, cancel, |event| {
        if let crate::agent::TurnEvent::TextDelta(chunk) = &event {
            full.push_str(chunk);
        }
        events.push(turn_event_value(&event));
    });
    if let Ok(turn) = &result {
        chat.record_turn(&turn.provider, &turn.model, &turn.usage);
    }
    chat.save()
        .map_err(|message| RuntimeError::new("chat_save_error", message))?;
    let result = result?;
    Ok(json!({
        "id": id,
        "text": full,
        "provider": result.provider,
        "model": result.model,
        "usage": result.usage,
        "events": events
    }))
}

fn turn_event_value(event: &crate::agent::TurnEvent) -> Value {
    match event {
        crate::agent::TurnEvent::TextDelta(text) => json!({"type":"text_delta","text":text}),
        crate::agent::TurnEvent::ToolStart { id, name } => {
            json!({"type":"tool_start","id":id,"name":name})
        }
        crate::agent::TurnEvent::ToolResult { id, name, result } => {
            json!({"type":"tool_result","id":id,"name":name,"result":result})
        }
        crate::agent::TurnEvent::Completed {
            provider,
            model,
            usage,
        } => json!({"type":"completed","provider":provider,"model":model,"usage":usage}),
    }
}

fn chat_info_value(info: &ChatInfo) -> Value {
    json!({
        "id": info.id,
        "created_at": info.created_at,
        "updated_at": info.updated_at,
        "provider": info.provider,
        "model": info.model,
        "title": info.title,
        "turns": info.turns,
        "usage": info.usage
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_session_cancellation_is_scoped_and_registration_is_released() {
        let registry = Mutex::new(HashMap::new());
        let session_a = crate::cancel::Token::new();
        let session_b = crate::cancel::Token::new();
        let guard_a = ActiveSessionTurn::register(&registry, "session-a", session_a.clone())
            .expect("first turn registers");
        let guard_b = ActiveSessionTurn::register(&registry, "session-b", session_b.clone())
            .expect("second session registers independently");
        let duplicate = match ActiveSessionTurn::register(
            &registry,
            "session-a",
            crate::cancel::Token::new(),
        ) {
            Ok(guard) => {
                drop(guard);
                panic!("same session cannot register a second active turn");
            }
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "session_busy");

        registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get("session-a")
            .expect("session A remains registered")
            .request();
        assert!(session_a.requested());
        assert!(!session_b.requested());

        drop(guard_a);
        let active = registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(!active.contains_key("session-a"));
        assert!(active.contains_key("session-b"));
        drop(active);
        drop(guard_b);
        assert!(
            registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        );
    }

    #[test]
    fn stateless_cancellation_is_scoped_by_request_id_and_registration_is_released() {
        let registry = Mutex::new(HashMap::new());
        let request_a = crate::cancel::Token::new();
        let request_b = crate::cancel::Token::new();
        let guard_a = ActiveStatelessTurn::register(&registry, "request-a", request_a.clone())
            .expect("first request registers");
        let guard_b = ActiveStatelessTurn::register(&registry, "request-b", request_b.clone())
            .expect("different request registers independently");
        let duplicate =
            ActiveStatelessTurn::register(&registry, "request-a", crate::cancel::Token::new())
                .err()
                .expect("duplicate request IDs are rejected");
        assert_eq!(duplicate.code, "request_busy");
        registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get("request-a")
            .expect("request A remains registered")
            .request();
        assert!(request_a.requested());
        assert!(!request_b.requested());
        drop(guard_a);
        assert!(
            registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get("request-b")
                .is_some()
        );
        drop(guard_b);
        assert!(
            registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        );
    }

    #[test]
    fn stateless_request_ids_are_bounded_and_path_safe() {
        assert!(valid_request_id("job_01-A"));
        assert!(!valid_request_id(""));
        assert!(!valid_request_id("../escape"));
        assert!(!valid_request_id("space id"));
        assert!(!valid_request_id(&"x".repeat(129)));
    }

    #[test]
    fn connection_permits_are_bounded_and_released() {
        let active = Arc::new(AtomicUsize::new(0));
        let permits: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| ConnectionPermit::acquire(&active).expect("permit within limit"))
            .collect();
        assert_eq!(active.load(Ordering::Acquire), MAX_CONNECTIONS);
        assert!(ConnectionPermit::acquire(&active).is_none());
        drop(permits);
        assert_eq!(active.load(Ordering::Acquire), 0);
        assert!(ConnectionPermit::acquire(&active).is_some());
    }

    #[test]
    fn generated_tokens_are_full_length_and_distinct() {
        let first = generate_token().expect("operating system random source");
        let second = generate_token().expect("operating system random source");
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn disconnect_watcher_cancels_a_closed_client_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let client = TcpStream::connect(listener.local_addr().expect("listener address"))
            .expect("loopback connection");
        let (server, _) = listener.accept().expect("accepted connection");
        let cancel = crate::cancel::Token::new();
        let watcher =
            DisconnectWatcher::start(&server, cancel.clone()).expect("disconnect watcher starts");
        drop(client);

        for _ in 0..50 {
            if cancel.requested() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cancel.requested(), "client close should cancel the request");
        drop(watcher);
    }

    #[test]
    fn disconnect_watcher_keeps_an_open_client_request_active() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let client = TcpStream::connect(listener.local_addr().expect("listener address"))
            .expect("loopback connection");
        let (server, _) = listener.accept().expect("accepted connection");
        let cancel = crate::cancel::Token::new();
        let watcher =
            DisconnectWatcher::start(&server, cancel.clone()).expect("disconnect watcher starts");
        std::thread::sleep(Duration::from_millis(150));
        assert!(!cancel.requested());
        drop(watcher);
        drop(client);
    }

    #[test]
    fn request_parser_rejects_ambiguous_or_unsupported_framing() {
        for request in [
            "POST /v1/turn HTTP/2\r\nContent-Length: 0\r\n\r\n",
            "POST /v1/turn HTTP/1.1\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
            "POST /v1/turn HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "POST /v1/turn HTTP/1.1\r\nContent-Length: invalid\r\n\r\n",
        ] {
            let error = read_request(&mut io::Cursor::new(request.as_bytes()))
                .expect_err("ambiguous framing must fail closed");
            assert!(matches!(error, RequestError::BadRequest(_)), "{request:?}");
        }
    }

    #[test]
    fn request_parser_bounds_headers_and_body_before_reading_payload() {
        let oversized_body = format!(
            "POST /v1/turn HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            BODY_LIMIT + 1
        );
        assert!(matches!(
            read_request(&mut io::Cursor::new(oversized_body.as_bytes())),
            Err(RequestError::TooLarge(BODY_LIMIT))
        ));

        let oversized_header = format!("GET / HTTP/1.1\r\nX-Pad: {}", "x".repeat(HEADER_LIMIT));
        assert!(matches!(
            read_request(&mut io::Cursor::new(oversized_header.as_bytes())),
            Err(RequestError::TooLarge(HEADER_LIMIT))
        ));
    }

    #[test]
    fn request_parser_rejects_truncated_body() {
        let request = b"POST /v1/turn HTTP/1.1\r\nContent-Length: 5\r\n\r\n{}";
        assert!(matches!(
            read_request(&mut io::Cursor::new(request)),
            Err(RequestError::BadRequest(_))
        ));
    }
}
