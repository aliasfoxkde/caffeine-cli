use crate::cancellation::CancellationToken;
use futures_util::future::{Either, select};
use reqwest::header::{
    AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT,
};
use reqwest::{Client, Response};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};

const ERROR_BODY_LIMIT: usize = 500;
const MODEL_BODY_LIMIT: usize = 8 * 1024 * 1024;
const STREAM_LINE_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Retryable,
    Permanent,
    Cancelled,
}

#[derive(Debug)]
pub struct ProviderError {
    pub kind: FailureKind,
    pub message: String,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

#[derive(Debug, Clone)]
pub struct Provider {
    pub name: String,
    pub url: String,
    pub key: String,
    pub api: String,
    pub body: Map<String, Value>,
    pub headers: BTreeMap<String, String>,
}

impl Provider {
    pub fn from_settings(name: &str, settings: &Value) -> Result<Self, ProviderError> {
        let settings = settings
            .as_object()
            .ok_or_else(|| permanent("provider settings must be an object"))?;
        let url = settings
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| permanent(format!("provider {name} has no URL")))?;
        let default_key = format!(
            "${}_API_KEY",
            name.chars()
                .map(|c| if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                })
                .collect::<String>()
        );
        let key = settings
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or(&default_key)
            .to_owned();
        let api = settings
            .get("api")
            .and_then(Value::as_str)
            .unwrap_or("chat")
            .to_owned();
        let body = settings
            .get("body")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut headers = BTreeMap::new();
        if let Some(values) = settings.get("headers").and_then(Value::as_object) {
            for (key, value) in values {
                if let Some(value) = value.as_str() {
                    headers.insert(key.clone(), value.to_owned());
                }
            }
        }
        Ok(Self {
            name: name.to_owned(),
            url: url.trim_end_matches('/').to_owned(),
            key,
            api,
            body,
            headers,
        })
    }

    fn resolved_headers(
        &self,
        environment: &BTreeMap<String, String>,
    ) -> Result<HeaderMap, ProviderError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(USER_AGENT, HeaderValue::from_static("a0lite"));
        let key = resolve(&self.key, environment);
        if !key.is_empty() {
            let value = HeaderValue::from_str(&format!("Bearer {key}"))
                .map_err(|_| permanent("provider authorization header is invalid"))?;
            headers.insert(AUTHORIZATION, value);
        }
        for (name, value) in &self.headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| permanent("provider header name is invalid"))?;
            let value = HeaderValue::from_str(&resolve(value, environment))
                .map_err(|_| permanent("provider header value is invalid"))?;
            headers.insert(name, value);
        }
        Ok(headers)
    }

    pub fn models(
        &self,
        environment: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, ProviderError> {
        self.require_chat_api()?;
        runtime()?.block_on(self.models_async(environment))
    }

    async fn models_async(
        &self,
        environment: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, ProviderError> {
        let client = client()?;
        let response = client
            .get(format!("{}/models", self.url))
            .headers(self.resolved_headers(environment)?)
            .send()
            .await
            .map_err(|_| unavailable(format!("{} cannot be reached", self.name)))?;
        let mut response = checked(self, response, environment, &CancellationToken::new()).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| unavailable(format!("{} model response failed", self.name)))?
        {
            if bytes.len().saturating_add(chunk.len()) > MODEL_BODY_LIMIT {
                return Err(permanent(format!(
                    "{} model response exceeded the size limit",
                    self.name
                )));
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() > MODEL_BODY_LIMIT {
            return Err(permanent(format!(
                "{} model response exceeded the size limit",
                self.name
            )));
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
            permanent(format!(
                "{} returned invalid model data: {error}",
                self.name
            ))
        })?;
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| permanent(format!("{} returned invalid model data", self.name)))?;
        let mut models = Vec::with_capacity(data.len());
        for model in data {
            let id = model
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| permanent(format!("{} returned invalid model data", self.name)))?;
            models.push(id.to_owned());
        }
        models.sort();
        Ok(models)
    }

    pub fn chat_completions<F, C>(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        environment: &BTreeMap<String, String>,
        on_text: F,
        on_tool_call: C,
    ) -> Result<ProviderReply, ProviderError>
    where
        F: FnMut(&str),
        C: FnMut(),
    {
        self.chat_completions_cancellable(
            model,
            messages,
            tools,
            environment,
            &CancellationToken::new(),
            on_text,
            on_tool_call,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn chat_completions_cancellable<F, C>(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        environment: &BTreeMap<String, String>,
        cancellation: &CancellationToken,
        on_text: F,
        on_tool_call: C,
    ) -> Result<ProviderReply, ProviderError>
    where
        F: FnMut(&str),
        C: FnMut(),
    {
        self.require_chat_api()?;
        runtime()?.block_on(self.chat_completions_async(
            model,
            messages,
            tools,
            environment,
            cancellation,
            on_text,
            on_tool_call,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn chat_completions_async<F, C>(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        environment: &BTreeMap<String, String>,
        cancellation: &CancellationToken,
        mut on_text: F,
        mut on_tool_call: C,
    ) -> Result<ProviderReply, ProviderError>
    where
        F: FnMut(&str),
        C: FnMut(),
    {
        if cancellation.is_cancelled() {
            return Err(cancelled_error());
        }
        let mut plain_messages = Vec::with_capacity(messages.len());
        for message in messages {
            if let Some(object) = message.as_object() {
                let mut plain = object.clone();
                plain.remove("_extras");
                plain_messages.push(Value::Object(plain));
            } else {
                plain_messages.push(message.clone());
            }
        }
        let mut body = json!({"model": model, "messages": plain_messages, "stream": true, "stream_options": {"include_usage": true}});
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools.to_vec());
        }
        if let Some(overrides) = body.as_object_mut() {
            for (key, value) in &self.body {
                overrides.insert(key.clone(), value.clone());
            }
        }
        let stream_client = client()?;
        let result = async {
            let request = stream_client
                .post(format!("{}/chat/completions", self.url))
                .headers(self.resolved_headers(environment)?)
                .json(&body)
                .send();
            let response = cancelable(request, cancellation)
                .await?
                .map_err(|_| unavailable(format!("{} request failed", self.name)))?;
            let response = checked(self, response, environment, cancellation).await?;
            self.consume_events(
                response,
                environment,
                cancellation,
                &mut on_text,
                &mut on_tool_call,
            )
            .await
        }
        .await;
        if matches!(&result, Err(error) if error.kind == FailureKind::Cancelled) {
            tokio::task::yield_now().await;
        }
        result
    }

    async fn consume_events<F, C>(
        &self,
        mut response: Response,
        environment: &BTreeMap<String, String>,
        cancellation: &CancellationToken,
        on_text: &mut F,
        on_tool_call: &mut C,
    ) -> Result<ProviderReply, ProviderError>
    where
        F: FnMut(&str),
        C: FnMut(),
    {
        let mut reply = json!({"role": "assistant", "content": ""});
        let mut reasoning = String::new();
        let mut usage = Value::Object(Map::new());
        let mut buffered = Vec::new();
        loop {
            if cancellation.is_cancelled() {
                return Err(cancelled_error());
            }
            let chunk = cancelable(response.chunk(), cancellation)
                .await?
                .map_err(|_| unavailable(format!("{} stream failed", self.name)))?;
            let Some(chunk) = chunk else { break };
            buffered.extend_from_slice(&chunk);
            while let Some(end) = buffered.iter().position(|byte| *byte == b'\n') {
                if end + 1 > STREAM_LINE_LIMIT {
                    return Err(permanent(format!(
                        "{} stream event exceeded the size limit",
                        self.name
                    )));
                }
                let remainder = buffered.split_off(end + 1);
                let line = std::mem::replace(&mut buffered, remainder);
                if consume_event_line(
                    &line[..line.len().saturating_sub(1)],
                    &mut reply,
                    &mut reasoning,
                    &mut usage,
                    self,
                    environment,
                    on_text,
                    on_tool_call,
                )? {
                    if !reasoning.trim().is_empty() {
                        reply["_extras"] = json!({"llm.reasoning": reasoning.trim()});
                    }
                    return Ok(ProviderReply {
                        message: reply,
                        usage,
                    });
                }
            }
            if buffered.len() > STREAM_LINE_LIMIT {
                return Err(permanent(format!(
                    "{} stream event exceeded the size limit",
                    self.name
                )));
            }
        }
        if !buffered.is_empty()
            && consume_event_line(
                &buffered,
                &mut reply,
                &mut reasoning,
                &mut usage,
                self,
                environment,
                on_text,
                on_tool_call,
            )?
        {
            if !reasoning.trim().is_empty() {
                reply["_extras"] = json!({"llm.reasoning": reasoning.trim()});
            }
            return Ok(ProviderReply {
                message: reply,
                usage,
            });
        }
        if !reasoning.trim().is_empty() {
            reply["_extras"] = json!({"llm.reasoning": reasoning.trim()});
        }
        Ok(ProviderReply {
            message: reply,
            usage,
        })
    }

    fn require_chat_api(&self) -> Result<(), ProviderError> {
        if self.api == "chat" {
            Ok(())
        } else {
            Err(permanent(format!(
                "{} uses unsupported provider API: {}",
                self.name, self.api
            )))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderReply {
    pub message: Value,
    pub usage: Value,
}

pub fn selected(settings: &Value) -> Result<(Provider, String), ProviderError> {
    if settings.get("provider").and_then(Value::as_str).is_none()
        || settings
            .get("model")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        return Err(permanent("No model is set. Run /model to choose one."));
    }
    let provider = current(settings)?;
    let model = settings
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| permanent("No model is set. Run /model to choose one."))?;
    Ok((provider, model.to_owned()))
}

pub fn current(settings: &Value) -> Result<Provider, ProviderError> {
    let name = settings
        .get("provider")
        .and_then(Value::as_str)
        .ok_or_else(|| permanent("No provider is set. Choose one with: provider <name>"))?;
    let provider = settings
        .get("providers")
        .and_then(|providers| providers.get(name))
        .ok_or_else(|| permanent(format!("Unknown provider: {name}")))?;
    Provider::from_settings(name, provider)
}

fn merge_tool_call(reply: &mut Value, piece: &Value) {
    let calls = reply
        .as_object_mut()
        .expect("assistant message is an object")
        .entry("tool_calls")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .expect("tool_calls is an array");
    let index = piece
        .get("index")
        .and_then(Value::as_u64)
        .unwrap_or(calls.len() as u64) as usize;
    if index >= calls.len() {
        calls.push(json!({"id":"", "type":"function", "function":{"name":"", "arguments":""}}));
    }
    let call_count = calls.len();
    let call = &mut calls[index.min(call_count - 1)];
    if let Some(id) = piece
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        call["id"] = json!(id);
    } else if call["id"].as_str().unwrap_or_default().is_empty() {
        call["id"] = json!(format!("call_{call_count}"));
    }
    if let Some(function) = piece.get("function") {
        for key in ["name", "arguments"] {
            if let Some(text) = function.get(key).and_then(Value::as_str) {
                call["function"][key] = json!(format!(
                    "{}{}",
                    call["function"][key].as_str().unwrap_or_default(),
                    text
                ));
            }
        }
    }
}

fn client() -> Result<Client, ProviderError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|_| "HTTP client initialization failed".to_owned())
    }) {
        Ok(client) => Ok(client.clone()),
        Err(message) => Err(unavailable(message.clone())),
    }
}

fn runtime() -> Result<&'static Runtime, ProviderError> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    match RUNTIME.get_or_init(|| {
        Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "async runtime initialization failed".to_owned())
    }) {
        Ok(runtime) => Ok(runtime),
        Err(message) => Err(unavailable(message.clone())),
    }
}

async fn cancelable<F>(
    future: F,
    cancellation: &CancellationToken,
) -> Result<F::Output, ProviderError>
where
    F: Future,
{
    match select(Box::pin(future), Box::pin(cancellation.cancelled())).await {
        Either::Left((output, _)) => Ok(output),
        Either::Right(((), _)) => Err(cancelled_error()),
    }
}

async fn checked(
    provider: &Provider,
    mut response: Response,
    environment: &BTreeMap<String, String>,
    cancellation: &CancellationToken,
) -> Result<Response, ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let kind = if retryable_status(status.as_u16()) {
        FailureKind::Retryable
    } else {
        FailureKind::Permanent
    };
    let mut body = Vec::new();
    while body.len() < ERROR_BODY_LIMIT {
        match cancelable(response.chunk(), cancellation).await? {
            Ok(Some(chunk)) => {
                let remaining = ERROR_BODY_LIMIT - body.len();
                body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
            }
            _ => break,
        }
    }
    let body = String::from_utf8_lossy(&body);
    let body = redact(body.trim(), provider, environment);
    let message = format!("{} answered {}: {}", provider.name, status.as_u16(), body);
    Err(ProviderError { kind, message })
}

fn redact(body: &str, provider: &Provider, environment: &BTreeMap<String, String>) -> String {
    let mut body = body.to_owned();
    let key = resolve(&provider.key, environment);
    if !key.is_empty() {
        body = body.replace(&key, "[redacted]");
    }
    for value in provider
        .headers
        .values()
        .map(|value| resolve(value, environment))
    {
        if !value.is_empty() {
            body = body.replace(&value, "[redacted]");
        }
    }
    body
}

fn retryable_status(status: u16) -> bool {
    status == 408 || status == 429 || status >= 500
}

#[allow(clippy::too_many_arguments)]
fn consume_event_line<F, C>(
    bytes: &[u8],
    reply: &mut Value,
    reasoning: &mut String,
    usage: &mut Value,
    provider: &Provider,
    environment: &BTreeMap<String, String>,
    on_text: &mut F,
    on_tool_call: &mut C,
) -> Result<bool, ProviderError>
where
    F: FnMut(&str),
    C: FnMut(),
{
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    let line = std::str::from_utf8(bytes)
        .map_err(|_| permanent(format!("{} returned invalid stream data", provider.name)))?;
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(false);
    };
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(true);
    }
    if data.is_empty() {
        return Ok(false);
    }
    let event: Value = serde_json::from_str(data).map_err(|error| {
        permanent(format!(
            "{} returned invalid stream data: {error}",
            provider.name
        ))
    })?;
    if let Some(error) = event.get("error") {
        let code = error.get("code").and_then(status_code);
        let message = redact(
            &format!("{}: {error}", provider.name),
            provider,
            environment,
        );
        return Err(if code.is_some_and(retryable_status) {
            unavailable(message)
        } else {
            permanent(message)
        });
    }
    if let Some(values) = event.get("usage").and_then(Value::as_object)
        && let Some(current) = usage.as_object_mut()
    {
        current.extend(
            values
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    if let Some(choices) = event.get("choices").and_then(Value::as_array) {
        for choice in choices {
            let Some(delta) = choice.get("delta").and_then(Value::as_object) else {
                continue;
            };
            if let Some(text) = delta
                .get("content")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                let is_first = reply["content"].as_str().unwrap_or_default().is_empty();
                let text = if is_first { text.trim_start() } else { text };
                if !text.is_empty() {
                    reply["content"] = Value::String(format!(
                        "{}{}",
                        reply["content"].as_str().unwrap_or_default(),
                        text
                    ));
                    on_text(text);
                }
            }
            for key in ["reasoning_content", "reasoning"] {
                if let Some(text) = delta.get(key).and_then(Value::as_str) {
                    reasoning.push_str(text);
                    break;
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for piece in calls {
                    on_tool_call();
                    merge_tool_call(reply, piece);
                }
            }
        }
    }
    Ok(false)
}

fn status_code(value: &Value) -> Option<u16> {
    value
        .as_u64()
        .and_then(|code| u16::try_from(code).ok())
        .or_else(|| value.as_str().and_then(|code| code.parse().ok()))
}
fn resolve(value: &str, environment: &BTreeMap<String, String>) -> String {
    value
        .strip_prefix('$')
        .map(|key| environment.get(key).cloned().unwrap_or_default())
        .unwrap_or_else(|| value.to_owned())
}
fn permanent(message: impl Into<String>) -> ProviderError {
    ProviderError {
        kind: FailureKind::Permanent,
        message: message.into(),
    }
}
fn unavailable(message: impl Into<String>) -> ProviderError {
    ProviderError {
        kind: FailureKind::Retryable,
        message: message.into(),
    }
}

pub fn cancelled_error() -> ProviderError {
    ProviderError {
        kind: FailureKind::Cancelled,
        message: "operation cancelled".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn fixture(status: &str, body: String) -> (String, thread::JoinHandle<String>) {
        let status = status.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let count = stream.read(&mut chunk).unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..count]);
                let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length: ")
                            .and_then(|value| value.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (format!("http://{address}/v1"), worker)
    }

    fn stalled_stream() -> (
        String,
        std::sync::mpsc::Receiver<()>,
        thread::JoinHandle<Result<(), String>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (headers_tx, headers_rx) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let count = stream.read(&mut chunk).unwrap();
                if count == 0 {
                    return Err("provider closed before streaming response headers".to_owned());
                }
                request.extend_from_slice(&chunk[..count]);
                let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            headers_tx.send(()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            match stream.read(&mut chunk) {
                Ok(0) => Ok(()),
                Err(error) => Err(format!("provider peer read failed: {error}")),
                Ok(count) => Err(format!("provider peer received {count} unexpected bytes")),
            }
        });
        (format!("http://{address}/v1"), headers_rx, worker)
    }

    fn provider(url: String) -> Provider {
        Provider {
            name: "fixture".into(),
            url,
            key: "$FIXTURE_KEY".into(),
            api: "chat".into(),
            body: Map::new(),
            headers: BTreeMap::from([("X-Test".into(), "$FIXTURE_HEADER".into())]),
        }
    }

    fn environment() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("FIXTURE_KEY".into(), "test-token".into()),
            ("FIXTURE_HEADER".into(), "present".into()),
        ])
    }

    #[test]
    fn models_are_sorted_and_auth_is_resolved_from_the_snapshot() {
        let (url, worker) = fixture(
            "200 OK",
            r#"{"data":[{"id":"z-model"},{"id":"a-model"}]}"#.into(),
        );
        let models = provider(url).models(&environment()).unwrap();
        assert_eq!(models, ["a-model", "z-model"]);
        let request = worker.join().unwrap().to_ascii_lowercase();
        assert!(request.contains("authorization: bearer test-token"));
        assert!(request.contains("x-test: present"));
    }

    #[test]
    fn streamed_reply_strips_extras_and_collects_reasoning_usage_and_tool_deltas() {
        let events = [
            json!({"choices":[{"delta":{"content":"  hello ","reasoning_content":"private "}}]}),
            json!({"choices":[{"delta":{"content":"world","reasoning":"thought","tool_calls":[{"index":0,"id":"call-1","function":{"name":"read","arguments":"{\"path\":"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a\"}"}}]}}],"usage":{"prompt_tokens":4,"completion_tokens":2,"total_tokens":6}}),
        ].into_iter().map(|event| format!("data: {event}\n\n")).collect::<String>() + "data: [DONE]\n\n";
        let (url, worker) = fixture("200 OK", events);
        let messages = vec![json!({"role":"user","content":"hi","_extras":{"private":true}})];
        let mut chunks = Vec::new();
        let mut endpoint = provider(url);
        endpoint.body.insert("temperature".into(), json!(0.2));
        let tools = [json!({"type":"function","function":{"name":"read"}})];
        let mut tool_pieces = 0;
        let result = endpoint
            .chat_completions(
                "fixture-model",
                &messages,
                &tools,
                &environment(),
                |text| chunks.push(text.to_owned()),
                || tool_pieces += 1,
            )
            .unwrap();
        assert_eq!(result.message["content"], "hello world");
        assert_eq!(
            result.message["_extras"]["llm.reasoning"],
            "private thought"
        );
        assert_eq!(result.message["tool_calls"][0]["function"]["name"], "read");
        assert_eq!(
            result.message["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"a\"}"
        );
        assert_eq!(result.usage["total_tokens"], 6);
        assert_eq!(chunks, ["hello ", "world"]);
        assert_eq!(tool_pieces, 2);
        let request = worker.join().unwrap();
        assert!(request.to_ascii_lowercase().contains("user-agent: a0lite"));
        let (_, body) = request.split_once("\r\n\r\n").unwrap();
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["stream"], true);
        assert_eq!(value["stream_options"]["include_usage"], true);
        assert_eq!(value["temperature"], 0.2);
        assert_eq!(value["tools"][0]["function"]["name"], "read");
        assert!(value["messages"][0].get("_extras").is_none());
    }

    #[test]
    fn transient_status_is_retryable_and_error_body_is_bounded() {
        let (url, worker) = fixture("503 Service Unavailable", "x".repeat(2000));
        let error = provider(url).models(&environment()).unwrap_err();
        worker.join().unwrap();
        assert_eq!(error.kind, FailureKind::Retryable);
        assert!(error.message.len() <= 550);
    }

    #[test]
    fn client_errors_are_permanent() {
        let (url, worker) = fixture("400 Bad Request", "invalid test-token present".into());
        let error = provider(url).models(&environment()).unwrap_err();
        worker.join().unwrap();
        assert_eq!(error.kind, FailureKind::Permanent);
        assert!(error.message.contains("fixture answered 400: invalid"));
        assert!(!error.message.contains("test-token"));
        assert!(!error.message.contains("present"));
    }

    #[test]
    fn malformed_model_entries_fail_instead_of_being_silently_dropped() {
        let (url, worker) = fixture("200 OK", r#"{"data":[{"id":"a"},{}]}"#.into());
        let error = provider(url).models(&environment()).unwrap_err();
        worker.join().unwrap();
        assert_eq!(error.kind, FailureKind::Permanent);
        assert_eq!(error.message, "fixture returned invalid model data");
    }

    #[test]
    fn custom_provider_apis_fail_closed_instead_of_using_chat_completions() {
        let settings = json!({"url":"http://127.0.0.1:1/v1","api":"gemini"});
        let provider = Provider::from_settings("custom", &settings).unwrap();
        let error = provider.models(&environment()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Permanent);
        assert_eq!(
            error.message,
            "custom uses unsupported provider API: gemini"
        );
    }

    #[test]
    fn streamed_rate_limit_is_retryable_and_echoed_credentials_are_redacted() {
        let (url, worker) = fixture(
            "200 OK",
            "data: {\"error\":{\"code\":429,\"message\":\"test-token present\"}}\n\n".into(),
        );
        let error = provider(url)
            .chat_completions("fixture-model", &[], &[], &environment(), |_| {}, || {})
            .unwrap_err();
        worker.join().unwrap();
        assert_eq!(error.kind, FailureKind::Retryable);
        assert!(!error.message.contains("test-token"));
        assert!(!error.message.contains("present"));
    }

    #[test]
    fn cancellation_interrupts_a_stalled_provider_stream() {
        let (url, headers_rx, worker) = stalled_stream();
        let cancellation = CancellationToken::new();
        let signal = cancellation.clone();
        let canceller = thread::spawn(move || {
            headers_rx.recv().unwrap();
            thread::sleep(Duration::from_millis(100));
            signal.cancel();
        });
        let started = std::time::Instant::now();
        let error = provider(url)
            .chat_completions_cancellable(
                "fixture-model",
                &[],
                &[],
                &environment(),
                &cancellation,
                |_| {},
                || {},
            )
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Cancelled);
        assert!(started.elapsed() < Duration::from_millis(500));
        canceller.join().unwrap();
        let peer_close = worker.join().unwrap();
        assert!(
            peer_close.is_ok(),
            "provider peer did not close after cancellation: {peer_close:?}"
        );
    }
}
