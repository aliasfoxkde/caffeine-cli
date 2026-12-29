use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempHome(std::path::PathBuf);

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct KillOnDrop(std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run_pair(args: &[&str]) -> Result<(Output, Output), Box<dyn std::error::Error>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let home = TempHome(std::env::temp_dir().join(format!(
        "a0lite-rust-parity-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;

    let mut reference = Command::new("python3");
    reference.arg("-B").arg(root.join("a0lite/__main__.py"));
    reference.args(args).current_dir(&home.0);
    let mut native = Command::new(env!("CARGO_BIN_EXE_caffeine"));
    native.args(args).current_dir(&home.0);

    reference
        .env("HOME", &home.0)
        .env("A0LITE_HOME", home.0.join(".a0lite"))
        .env_remove("A0LITE_SESSION");
    native
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .env_remove("A0LITE_SESSION");

    Ok((reference.output()?, native.output()?))
}

#[test]
fn launch_validation_matches_python_stdout_stderr_and_exit_code()
-> Result<(), Box<dyn std::error::Error>> {
    for args in [
        &["--config"][..],
        &["--config=[]"],
        &["--session=abc", "--isolated", "model"],
        &["--session=abc", "--config={}", "model"],
    ] {
        let (reference, native) = run_pair(args)?;
        assert_eq!(
            native.status.code(),
            reference.status.code(),
            "args: {args:?}"
        );
        assert_eq!(native.stdout, reference.stdout, "args: {args:?}");
        assert_eq!(native.stderr, reference.stderr, "args: {args:?}");
    }
    Ok(())
}

#[test]
fn pipe_health_check_matches_python_stdout_stderr_and_exit_code()
-> Result<(), Box<dyn std::error::Error>> {
    let (reference, native) = run_pair(&["--session=", "pipe", "--check"])?;
    assert_eq!(native.status.code(), reference.status.code());
    assert_eq!(native.stdout, reference.stdout);
    assert_eq!(native.stderr, reference.stderr);
    Ok(())
}

#[test]
fn help_json_lists_only_supported_commands_and_states_limits()
-> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["help", "--json"])
        .output()?;
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let document: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(document["name"], "caffeine");
    assert_eq!(document["status"], "ready");
    let commands = document["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 24);
    assert!(
        commands
            .iter()
            .all(|command| command["status"] == "implemented")
    );
    assert!(commands.iter().any(|command| command["name"] == "pipe"));
    assert!(commands.iter().any(|command| command["name"] == "models"));
    assert!(commands.iter().any(|command| command["name"] == "ask"));
    assert!(commands.iter().any(|command| command["name"] == "chat"));
    assert!(commands.iter().any(|command| command["name"] == "config"));
    assert!(commands.iter().any(|command| command["name"] == "provider"));
    assert!(commands.iter().any(|command| command["name"] == "model"));
    assert_eq!(
        commands
            .iter()
            .find(|command| command["name"] == "help")
            .unwrap()["aliases"],
        serde_json::json!(["?"])
    );
    assert_eq!(
        commands
            .iter()
            .find(|command| command["name"] == "chat")
            .unwrap()["aliases"],
        serde_json::json!(["new"])
    );
    assert!(commands.iter().any(|command| command["name"] == "mcp"));
    assert_eq!(
        commands
            .iter()
            .find(|command| command["name"] == "reasoning")
            .unwrap()["aliases"],
        serde_json::json!(["thinking", "effort"])
    );
    assert!(
        document["launch_options"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option["name"] == "--session=<id>"
                && option["behavior"]
                    == "Rejected with an explicit error; session routing is not implemented.")
    );
    Ok(())
}

#[test]
fn question_mark_alias_uses_the_native_help_contract() -> Result<(), Box<dyn std::error::Error>> {
    let help = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["help", "--json"])
        .output()?;
    let alias = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["?", "--json"])
        .output()?;

    assert_eq!(alias.status.code(), help.status.code());
    assert_eq!(alias.stdout, help.stdout);
    assert_eq!(alias.stderr, help.stderr);
    Ok(())
}

#[test]
fn ask_command_streams_bounded_machine_events_and_uses_the_python_prompt_contract()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-ask-command-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    let state_home = home.0.join(".caffeine-cli");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(global.join("prompts"))?;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider": "fixture",
            "model": "test-model",
            "providers": {"fixture": {
                "url": endpoint,
                "key": "$MODEL_API_KEY",
                "body": {"temperature": 0.7, "stop": ["x"]},
                "models": {"test-model": {"body": {"temperature": 0.2, "stop": null}}}
            }}
        }))?,
    )?;
    std::fs::write(global.join("prompts/system.md"), "Test system prompt")?;

    let server = std::thread::spawn(move || -> std::io::Result<(String, String)> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut buffer = [0_u8; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            request.extend_from_slice(&buffer[..count]);
            if let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&request[..body_start]).to_ascii_lowercase();
        let content_length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")
                    .and_then(|value| value.trim().parse::<usize>().ok())
            })
            .unwrap_or(0);
        while request.len() < body_start + content_length {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        let body = String::from_utf8_lossy(&request[body_start..]).into_owned();
        let response = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hello\",\"reasoning_content\":\"private reasoning\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" world\"}}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}\n\n",
            "data: [DONE]\n\n"
        );
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        )?;
        Ok((headers, body))
    });

    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "--jsonl", "summarize", "the", "fixture"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env("MODEL_API_KEY", "fixture-secret")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private reasoning"));
    let events = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        events[0],
        serde_json::json!({"type":"text_delta","text":"hello"})
    );
    assert_eq!(
        events[1],
        serde_json::json!({"type":"text_delta","text":" world"})
    );
    assert_eq!(events[2]["type"], "completed");
    assert_eq!(events[2]["usage"]["total_tokens"], 5);
    let (headers, body) = server.join().expect("fixture server panicked")?;
    assert!(headers.contains("authorization: bearer fixture-secret"));
    let request: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(request["model"], "test-model");
    assert_eq!(
        request["messages"][0]["content"]
            .as_str()
            .unwrap()
            .split("\n\n<cwd>")
            .next(),
        Some("Test system prompt")
    );
    assert_eq!(request["messages"][1]["content"], "summarize the fixture");
    assert_eq!(request["temperature"], 0.2);
    assert!(request.get("stop").is_none());
    assert_eq!(request["stream"], true);
    assert!(request.get("tools").is_none());
    Ok(())
}

#[cfg(unix)]
#[test]
fn ask_ctrl_c_cancels_a_stalled_provider_request() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;
    use std::sync::mpsc;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-cancel-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state = home.0.join("native-state");
    let global = state.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"cancel-model",
            "providers":{"fixture":{"url":endpoint,"key":"$FIXTURE_KEY"}}
        }))?,
    )?;
    let (ready, request_started) = mpsc::channel();
    let provider = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Ok(());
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
        stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )?;
        stream.flush()?;
        ready.send(()).map_err(std::io::Error::other)?;
        std::thread::sleep(std::time::Duration::from_millis(400));
        Ok(())
    });
    let child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "--jsonl", "cancel this request"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state)
        .env("FIXTURE_KEY", "synthetic-key")
        .env_remove("A0LITE_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    request_started.recv_timeout(std::time::Duration::from_secs(5))?;
    let signal = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()?;
    assert!(signal.success());
    let output = child.wait_with_output()?;
    provider.join().unwrap()?;
    assert_eq!(output.status.code(), Some(130));
    let lines = String::from_utf8(output.stdout)?;
    assert!(lines.lines().any(|line| {
        serde_json::from_str::<serde_json::Value>(line)
            .is_ok_and(|event| event["code"] == "cancelled")
    }));
    Ok(())
}

#[test]
fn ask_tools_runs_bounded_terminal_calls_and_continues_the_provider_turn()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn request(stream: &mut std::net::TcpStream) -> std::io::Result<serde_json::Value> {
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended before headers",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        serde_json::from_slice(&bytes[body_start..body_start + length])
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-ask-tools-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    let state_home = home.0.join(".caffeine-cli");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":endpoint,"key":"$MODEL_API_KEY"}}
        }))?,
    )?;

    let server = std::thread::spawn(move || -> std::io::Result<Vec<serde_json::Value>> {
        let mut requests = Vec::new();
        for (index, command) in [
            "printf unauthorized > denied.txt",
            "printf tool-ok > result.txt; printf tool-ran",
        ]
        .into_iter()
        .enumerate()
        {
            let (mut stream, _) = listener.accept()?;
            requests.push(request(&mut stream)?);
            let arguments = serde_json::to_string(&serde_json::json!({"command":command}))
                .map_err(std::io::Error::other)?;
            let call = serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":format!("call-{index}"),"type":"function","function":{"name":"terminal","arguments":arguments}}]}}]});
            let events = format!("data: {call}\n\ndata: [DONE]\n\n");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}",
                events.len()
            )?;
        }
        let (mut final_stream, _) = listener.accept()?;
        requests.push(request(&mut final_stream)?);
        let events =
            "data: {\"choices\":[{\"delta\":{\"content\":\"finished\"}}]}\n\ndata: [DONE]\n\n";
        write!(
            final_stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}",
            events.len()
        )?;
        Ok(requests)
    });

    let denied = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "--jsonl", "must not execute a shell tool"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env("MODEL_API_KEY", "fixture-secret")
        .output()?;
    assert!(!denied.status.success());
    assert!(!home.0.join("denied.txt").exists());

    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "--tools", "--jsonl", "create a result file"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env("MODEL_API_KEY", "fixture-secret")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.0.join("result.txt"))?,
        "tool-ok"
    );
    let lines = String::from_utf8(output.stdout)?;
    let events = lines
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "tool_start" && event["name"] == "terminal")
    );
    assert!(events.iter().any(|event| event["type"] == "tool_result"
        && event["result"].as_str().unwrap().contains("tool-ran")));
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "text_delta" && event["text"] == "finished")
    );
    let requests = server.join().map_err(|_| "provider fixture panicked")??;
    assert_eq!(requests.len(), 3);
    assert!(requests[0].get("tools").is_none());
    assert_eq!(requests[1]["tools"][0]["function"]["name"], "terminal");
    assert!(
        requests[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["role"] == "tool"
                && message["content"].as_str().unwrap().contains("tool-ran"))
    );
    Ok(())
}

#[test]
fn models_command_uses_the_native_snapshot_and_process_environment_precedence()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-models-command-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state_home = home.0.join(".caffeine-cli");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider": "fixture",
            "providers": {"fixture": {
                "url": endpoint,
                "key": "$MODEL_API_KEY",
                "headers": {"X-Fixture": "$EXTRA_HEADER"}
            }}
        }))?,
    )?;
    std::fs::write(
        global.join(".env"),
        "MODEL_API_KEY=file-token\nEXTRA_HEADER=file-header\n",
    )?;

    let server = std::thread::spawn(move || -> std::io::Result<String> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut buffer = [0_u8; 2048];
        loop {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let response_body = r#"{"data":[{"id":"b"},{"id":"a"}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        )?;
        Ok(String::from_utf8_lossy(&request).into_owned())
    });

    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["models", "--json"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env("MODEL_API_KEY", "process-token")
        .env("EXTRA_HEADER", "process-header")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let document: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(document["provider"], "fixture");
    assert_eq!(document["models"], serde_json::json!(["a", "b"]));
    let request = server.join().expect("fixture server panicked")?;
    let request = request.to_ascii_lowercase();
    assert!(request.starts_with("get /v1/models http/1.1"));
    assert!(request.contains("authorization: bearer process-token"));
    assert!(request.contains("x-fixture: process-header"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn bare_start_creates_native_chat_without_python_fallback() -> Result<(), Box<dyn std::error::Error>>
{
    use std::os::unix::fs::PermissionsExt;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-no-fallback-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    let bin = home.0.join("bin");
    std::fs::create_dir_all(&bin)?;
    let python_runtime = bin.join("a0lite");
    std::fs::write(
        &python_runtime,
        "#!/bin/sh\nprintf 'unexpected fallback\\n'\n",
    )?;
    std::fs::set_permissions(&python_runtime, std::fs::Permissions::from_mode(0o755))?;

    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .arg(r#"--config={"provider":"fixture","model":"test-model","providers":{"fixture":{"url":"http://127.0.0.1:1/v1","key":"fixture-token"}}}"#)
        .env("PATH", &bin)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .current_dir(&home.0)
        .output()?;

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Chat "), "{stderr}");
    let state = home.0.join(".caffeine-cli");
    assert_eq!(caffeine_cli::chat_store::list_chats(&state)?.len(), 1);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("unexpected fallback"));
    Ok(())
}

#[test]
fn chat_jsonl_persists_turns_and_resume_sends_history() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;

    fn read_request(stream: &mut std::net::TcpStream) -> std::io::Result<serde_json::Value> {
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        serde_json::from_slice(&bytes[body_start..body_start + length])
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-chat-turns-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    let state_home = home.0.join("native-state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":"http://127.0.0.1:9/v1","key":"base-token"}}
        }))?,
    )?;
    let server = std::thread::spawn(move || -> std::io::Result<Vec<serde_json::Value>> {
        let mut requests = Vec::new();
        for answer in ["first answer", "second answer"] {
            let (mut stream, _) = listener.accept()?;
            requests.push(read_request(&mut stream)?);
            let response = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{answer}\"}}}}]}}\n\ndata: {{\"choices\":[{{\"delta\":{{}}}}],\"usage\":{{\"total_tokens\":2}}}}\n\ndata: [DONE]\n\n"
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(requests)
    });

    fn run_chat(
        home: &std::path::Path,
        state: &std::path::Path,
        args: &[&str],
        input: &[u8],
    ) -> std::io::Result<Output> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(home)
            .env("HOME", home)
            .env("CAFFEINE_HOME", state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().expect("piped stdin").write_all(input)?;
        child.wait_with_output()
    }

    let isolated_config = serde_json::json!({
        "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
    });
    let isolated_config_arg = format!("--config={isolated_config}");
    let first = run_chat(
        &home.0,
        &state_home,
        &["--isolated", &isolated_config_arg, "chat", "--jsonl"],
        b"first question\nexit\n",
    )?;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_events = String::from_utf8(first.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let id = first_events[0]["id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let resumed = run_chat(
        &home.0,
        &state_home,
        &["chat", "--jsonl", &id],
        b"second question\nquit\n",
    )?;
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let resumed_events = String::from_utf8(resumed.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(resumed_events[0]["id"], id);
    assert_eq!(resumed_events.last().unwrap()["type"], "session_ended");
    let history =
        std::fs::read_to_string(state_home.join("chats").join(&id).join("messages.jsonl"))?;
    assert!(history.contains("first question"));
    assert!(history.contains("second answer"));
    let saved_settings: serde_json::Value = serde_json::from_slice(&std::fs::read(
        state_home.join("chats").join(&id).join("config.json"),
    )?)?;
    assert_eq!(saved_settings["providers"]["fixture"]["url"], endpoint);
    let requests = server.join().expect("fixture server panicked")?;
    assert_eq!(requests.len(), 2);
    let messages = requests[1]["messages"].as_array().expect("message history");
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "first question")
    );
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "first answer")
    );
    assert_eq!(messages.last().unwrap()["content"], "second question");

    let listed = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["chat", "list", "--json"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .output()?;
    assert!(listed.status.success());
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout)?;
    assert_eq!(listed["chats"][0]["id"], id);
    assert_eq!(listed["chats"][0]["provider"], "fixture");
    assert_eq!(listed["chats"][0]["model"], "test-model");
    assert_eq!(listed["chats"][0]["turns"], 2);
    assert_eq!(listed["chats"][0]["usage"]["total_tokens"], 4);
    assert!(listed["chats"][0]["updated_at"].as_u64().is_some());
    assert!(listed["chats"][0]["created_at"].as_u64().is_some());
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(
        state_home.join("chats").join(&id).join("meta.json"),
    )?)?;
    assert_eq!(metadata["provider"], "fixture");
    assert_eq!(metadata["model"], "test-model");
    assert_eq!(metadata["turns"], 2);
    assert_eq!(metadata["usage"]["total_tokens"], 4);
    assert_eq!(
        metadata["cwd"],
        home.0.as_os_str().to_string_lossy().as_ref()
    );
    let exported = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["chat", "export", &id, "--jsonl"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .output()?;
    assert!(exported.status.success());
    assert_eq!(String::from_utf8(exported.stdout)?.lines().count(), 5);
    let cleared = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["chat", "clear", &id])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .output()?;
    assert!(cleared.status.success());
    assert!(caffeine_cli::chat_store::list_chats(&state_home)?.is_empty());
    Ok(())
}

#[test]
fn interactive_chat_commands_update_metadata_and_settings() -> Result<(), Box<dyn std::error::Error>>
{
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-chat-commands-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("native-state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    std::fs::create_dir_all(home.0.join("work"))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"model-1",
            "providers":{"fixture":{
                "url":endpoint,
                "key":"fixture-token",
                "models":{"model-1":{"body":{}},"model-2":{"body":{}}}
            }}
        }))?,
    )?;
    let server = std::thread::spawn(move || -> std::io::Result<Vec<serde_json::Value>> {
        let mut requests = Vec::new();
        for answer in ["first answer", "second answer"] {
            let (mut stream, _) = listener.accept()?;
            let mut bytes = Vec::new();
            let mut chunk = [0; 2048];
            let body_start;
            loop {
                let count = stream.read(&mut chunk)?;
                if count == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "request ended early",
                    ));
                }
                bytes.extend_from_slice(&chunk[..count]);
                if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                    body_start = index + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
            let length = headers
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")?
                        .trim()
                        .parse::<usize>()
                        .ok()
                })
                .unwrap_or(0);
            while bytes.len() < body_start + length {
                let count = stream.read(&mut chunk)?;
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..count]);
            }
            let request: serde_json::Value =
                serde_json::from_slice(&bytes[body_start..body_start + length])?;
            requests.push(request);
            let response = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{answer}\"}}}}]}}\n\ndata: [DONE]\n\n"
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(requests)
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["chat", "--jsonl"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().expect("child stdin is piped");
        write!(
            stdin,
            "/model model-2\n/params temperature=0.7\n/reasoning high\n/title My chat\n/cwd work\n/help\nfirst\n/continue\n/provider fixture\nexit\n"
        )?;
    }
    drop(child.stdin.take());
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let events = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let commands: Vec<&str> = events
        .iter()
        .filter(|event| event["type"] == "command_output")
        .filter_map(|event| event["command"].as_str())
        .collect();
    for expected in [
        "/model",
        "/params",
        "/reasoning",
        "/title",
        "/cwd",
        "/help",
        "/provider",
    ] {
        assert!(
            commands.contains(&expected),
            "missing {expected}: {events:?}"
        );
    }
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "text_delta" && event["text"] == "first answer")
    );
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "text_delta" && event["text"] == "second answer")
    );
    assert_eq!(events.last().unwrap()["type"], "session_ended");
    let id = events[0]["id"].as_str().expect("session id");
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(
        state_home.join("chats").join(id).join("meta.json"),
    )?)?;
    assert_eq!(metadata["title"], "My chat");
    assert_eq!(metadata["provider"], "fixture");
    assert_eq!(metadata["model"], "model-2");
    assert_eq!(metadata["turns"], 2);
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(global.join("config.json"))?)?;
    assert_eq!(stored["model"], "model-2");
    assert_eq!(
        stored["providers"]["fixture"]["models"]["model-2"]["body"]["temperature"],
        0.7
    );
    assert_eq!(
        stored["providers"]["fixture"]["models"]["model-2"]["body"]["reasoning_effort"],
        "high"
    );
    let requests = server.join().map_err(|_| "chat fixture panicked")??;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["model"], "model-2");
    assert_eq!(requests[0]["temperature"], 0.7);
    assert_eq!(requests[0]["reasoning_effort"], "high");
    let messages = requests[1]["messages"].as_array().expect("messages");
    assert_eq!(messages.last().unwrap()["role"], "assistant");
    assert_eq!(messages.last().unwrap()["content"], "first answer");
    Ok(())
}

#[test]
fn unsupported_commands_fail_with_a_stable_error_code() -> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-unsupported-command-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;

    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["nonexistent-command"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .current_dir(&home.0)
        .output()?;

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Error[unsupported_command]"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("caffeine help --json"));
    Ok(())
}

#[test]
fn help_alias_and_exit_aliases_match_native_behavior() -> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-aliases-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", home.0.join("state"))
            .output()
    };
    let help = run(&["help"])?;
    let alias = run(&["?"])?;
    assert!(help.status.success());
    assert_eq!(help.stdout, alias.stdout);
    assert_eq!(help.stderr, alias.stderr);
    for alias in ["exit", "quit"] {
        let output = run(&[alias])?;
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
    }
    Ok(())
}

#[test]
fn status_json_reports_supported_and_unavailable_capabilities()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-status-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["status", "--json"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .current_dir(&home.0)
        .output()?;

    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value["runtime_status"], "ready");
    assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(value["capabilities"]["one_shot_chat"], true);
    assert_eq!(value["capabilities"]["interactive_chat"], true);
    assert_eq!(value["capabilities"]["chat_history"], true);
    assert_eq!(value["capabilities"]["config_write"], true);
    assert_eq!(value["capabilities"]["mcp"], true);
    assert_eq!(value["capabilities"]["mcp_cancellation"], true);
    assert_eq!(value["capabilities"]["api"], true);
    assert_eq!(value["capabilities"]["api_auth"], true);
    assert_eq!(value["capabilities"]["acp"], true);
    assert_eq!(value["capabilities"]["acp_cancellation"], true);
    assert_eq!(value["capabilities"]["tool_execution"], true);
    assert_eq!(
        value["capabilities"]["tool_execution_requires_explicit_cli_grant"],
        true
    );
    assert_eq!(value["capabilities"]["process_handoff"], false);
    assert!(
        value["commands"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("provider"))
    );
    assert!(
        value["commands"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("model"))
    );
    Ok(())
}

#[test]
fn mcp_stdio_initializes_lists_tools_and_invokes_status() -> Result<(), Box<dyn std::error::Error>>
{
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-mcp-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state_home = home.0.join(".caffeine-cli");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"mcp-model", "providers":{"fixture":{"url":endpoint,"key":"$MODEL_API_KEY"}}
        }))?,
    )?;
    let provider = std::thread::spawn(move || -> std::io::Result<serde_json::Value> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut buffer = [0_u8; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            request.extend_from_slice(&buffer[..count]);
            if let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&request[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while request.len() < body_start + length {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        let request_body: serde_json::Value =
            serde_json::from_slice(&request[body_start..body_start + length])
                .map_err(std::io::Error::other)?;
        let response_body = "data: {\"choices\":[{\"delta\":{\"content\":\"mcp answer\"}}]}\n\ndata: {\"choices\":[{\"delta\":{}}],\"usage\":{\"total_tokens\":2}}\n\ndata: [DONE]\n\n";
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        )?;
        Ok(request_body)
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .arg("mcp")
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env("MODEL_API_KEY", "fixture-secret")
        .current_dir(&home.0)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().expect("child stdin is piped");
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"protocolVersion\":\"2025-11-25\"}}}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{{\"name\":\"caffeine_status\",\"arguments\":{{}}}}}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{{\"name\":\"caffeine_ask\",\"arguments\":{{\"prompt\":\"say hello\"}}}}}}"
        )?;
    }
    drop(child.stdin.take());
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let lines = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "caffeine");
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 3);
    assert_eq!(lines[2]["id"], 3);
    assert_eq!(
        lines[2]["result"]["structuredContent"]["runtime"],
        "caffeine"
    );
    assert_eq!(lines[3]["id"], 4);
    assert_eq!(lines[3]["result"]["content"][0]["text"], "mcp answer");
    assert_eq!(
        lines[3]["result"]["structuredContent"]["provider"],
        "fixture"
    );
    let request = provider
        .join()
        .map_err(|_| "MCP provider fixture panicked")??;
    assert_eq!(request["model"], "mcp-model");
    assert!(request.get("tools").is_none());
    Ok(())
}

#[test]
fn mcp_modern_protocol_discovers_and_serves_tools_without_a_handshake()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-mcp-modern-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .arg("mcp")
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .current_dir(&home.0)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().expect("child stdin is piped");
        let meta = serde_json::json!({
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}
        });
        for (id, method) in [(1, "server/discover"), (2, "tools/list")] {
            let request = serde_json::json!({
                "jsonrpc":"2.0", "id":id, "method":method, "params":{"_meta":meta.clone()}
            });
            writeln!(stdin, "{request}")?;
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let responses = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(responses.len(), 2);
    assert!(
        responses[0]["result"]["supportedVersions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "2026-07-28")
    );
    assert_eq!(
        responses[0]["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "caffeine"
    );
    assert_eq!(responses[1]["result"]["resultType"], "complete");
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 3);
    assert_eq!(
        responses[1]["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "caffeine"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn mcp_notification_cancels_an_inflight_ask_without_a_response()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-mcp-cancel-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
        }))?,
    )?;
    let (connected_tx, connected_rx) = mpsc::channel();
    let _server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut chunk = [0; 2048];
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..count]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length:")?
                            .trim()
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if let Some(index) = request.windows(4).position(|w| w == b"\r\n\r\n")
                    && request.len() >= index + 4 + length
                {
                    break;
                }
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        )?;
        stream.flush()?;
        let _ = connected_tx.send(());
        std::thread::sleep(Duration::from_secs(5));
        Ok(())
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .arg("mcp")
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .current_dir(&home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().expect("child stdin is piped");
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"protocolVersion\":\"2025-11-25\"}}}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{{\"name\":\"caffeine_ask\",\"arguments\":{{\"prompt\":\"wait for the fixture\"}}}}}}"
        )?;
        connected_rx.recv_timeout(Duration::from_secs(2))?;
        let started = Instant::now();
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{{\"requestId\":2,\"reason\":\"client cancelled\"}}}}"
        )?;
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}}"
        )?;
        drop(child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = child.try_wait()? {
                assert!(status.success());
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                return Err("cancelled MCP request did not stop promptly".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(started.elapsed() < Duration::from_secs(2));
    }
    let mut stdout = String::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut stdout)?;
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_string(&mut stderr)?;
    assert!(stderr.is_empty(), "{stderr}");
    let responses = stdout
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(responses.len(), 2, "{stdout}");
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[1]["id"], 3);
    assert!(responses.iter().all(|response| response["id"] != 2));
    Ok(())
}

#[test]
fn params_and_reasoning_commands_persist_effective_request_settings()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-params-command-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state = home.0.join("native-state");
    let config = state.join("config/.a0lite/config.json");
    std::fs::create_dir_all(config.parent().unwrap())?;
    std::fs::write(
        &config,
        serde_json::to_vec(&serde_json::json!({
            "provider": "fixture",
            "model": "model-1",
            "providers": {"fixture": {
                "url": "http://127.0.0.1:1/v1",
                "body": {"temperature": 0.1, "keep": true},
                "models": {"model-1": {"body": {"top_p": 0.9}}}
            }}
        }))?,
    )?;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env_remove("A0LITE_HOME")
            .output()
    };

    let initial = run(&["params"])?;
    assert!(
        initial.status.success(),
        "{}",
        String::from_utf8_lossy(&initial.stderr)
    );
    let body: serde_json::Value = serde_json::from_slice(&initial.stdout)?;
    assert_eq!(body["temperature"], 0.1);
    assert_eq!(body["top_p"], 0.9);
    assert_eq!(body["keep"], true);

    let set = run(&[
        "params",
        "temperature=0.7",
        "system=You are helpful",
        "providers/fixture/body/extra=1",
    ])?;
    assert!(
        set.status.success(),
        "{}",
        String::from_utf8_lossy(&set.stderr)
    );
    let body: serde_json::Value = serde_json::from_slice(&set.stdout)?;
    assert_eq!(body["temperature"], 0.7);
    assert_eq!(body["system"], "You are helpful");
    assert_eq!(body["extra"], 1);
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert_eq!(
        stored["providers"]["fixture"]["models"]["model-1"]["body"]["temperature"],
        0.7
    );
    assert_eq!(
        stored["providers"]["fixture"]["models"]["model-1"]["body"]["system"],
        "You are helpful"
    );
    assert_eq!(stored["providers"]["fixture"]["body"]["extra"], 1);

    let cleared = run(&["params", "temperature="])?;
    assert!(cleared.status.success());
    let body: serde_json::Value = serde_json::from_slice(&cleared.stdout)?;
    assert!(body.get("temperature").is_none());
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert!(stored["providers"]["fixture"]["models"]["model-1"]["body"]["temperature"].is_null());

    let invalid = run(&["params", "not-a-pair"])?;
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Error[invalid_arguments]"));

    assert_eq!(String::from_utf8(run(&["reasoning"])?.stdout)?, "default\n");
    let set = run(&["reasoning", "high"])?;
    assert!(set.status.success());
    assert_eq!(
        String::from_utf8(set.stdout)?,
        "Reasoning changed to high\n"
    );
    assert_eq!(String::from_utf8(run(&["thinking"])?.stdout)?, "high\n");
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert_eq!(
        stored["providers"]["fixture"]["models"]["model-1"]["body"]["reasoning_effort"],
        "high"
    );
    assert!(run(&["reasoning", "default"])?.status.success());
    assert_eq!(String::from_utf8(run(&["effort"])?.stdout)?, "default\n");
    Ok(())
}

#[test]
fn cwd_and_chat_title_commands_update_state() -> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-cwd-title-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(home.0.join("work"))?;
    let state = home.0.join("native-state");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env_remove("A0LITE_HOME")
            .output()
    };
    let shown = run(&["cwd"])?;
    assert!(shown.status.success());
    assert_eq!(
        String::from_utf8(shown.stdout)?.trim(),
        std::fs::canonicalize(&home.0)?.display().to_string()
    );
    let changed = run(&["cwd", "work"])?;
    assert!(
        changed.status.success(),
        "{}",
        String::from_utf8_lossy(&changed.stderr)
    );
    assert_eq!(
        String::from_utf8(changed.stdout)?.trim(),
        format!(
            "Working directory changed to {}",
            std::fs::canonicalize(home.0.join("work"))?.display()
        )
    );
    let chat = caffeine_cli::chat_store::Chat::create(&state, &home.0)?;
    let id = chat.id.clone();
    drop(chat);
    let empty = run(&["chat", "title", &id])?;
    assert!(empty.status.success());
    assert_eq!(String::from_utf8(empty.stdout)?, "This chat has no title\n");
    let named = run(&["chat", "title", &id, "My", "chat"])?;
    assert!(
        named.status.success(),
        "{}",
        String::from_utf8_lossy(&named.stderr)
    );
    assert_eq!(String::from_utf8(named.stdout)?, "Chat named My chat\n");
    let shown = run(&["chat", "title", &id])?;
    assert_eq!(String::from_utf8(shown.stdout)?, "My chat\n");
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(
        state.join("chats").join(&id).join("meta.json"),
    )?)?;
    assert_eq!(metadata["title"], "My chat");
    let listed: serde_json::Value =
        serde_json::from_slice(&run(&["chat", "list", "--json"])?.stdout)?;
    assert_eq!(listed["chats"][0]["title"], "My chat");
    Ok(())
}

#[test]
fn native_config_commands_persist_atomically_and_redact_secrets()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-config-command-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state = home.0.join("native-state");
    let caffeine = env!("CARGO_BIN_EXE_caffeine");
    let run = |args: &[&str]| {
        Command::new(caffeine)
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env(
                "CAFFEINE_INSTALL_ROOT",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
            )
            .env_remove("A0LITE_HOME")
            .output()
    };
    let secret = serde_json::to_string("do-not-print-this")?;
    let set = run(&["config", "set", "/providers/fixture/key", &secret])?;
    assert!(
        set.status.success(),
        "status={:?}, stdout={}, stderr={}",
        set.status,
        String::from_utf8_lossy(&set.stdout),
        String::from_utf8_lossy(&set.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&set.stdout)?["ok"],
        true
    );
    let config = state.join("config/.a0lite/config.json");
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert_eq!(stored["providers"]["fixture"]["key"], "do-not-print-this");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&config)?.permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(config.parent().unwrap())?
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }
    let get = run(&["config", "get", "/providers/fixture/key"])?;
    assert!(get.status.success());
    let get_text = String::from_utf8(get.stdout)?;
    let get: serde_json::Value = serde_json::from_str(&get_text)?;
    assert_eq!(get["value"], "[redacted]");
    assert!(!get_text.contains("do-not-print-this"));
    let show = run(&["config", "show"])?;
    assert!(show.status.success());
    assert!(!String::from_utf8_lossy(&show.stdout).contains("do-not-print-this"));
    let forget = run(&["config", "forget", "/providers/fixture/key"])?;
    assert!(forget.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&forget.stdout)?["removed"],
        true
    );
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert!(stored["providers"]["fixture"].get("key").is_none());
    Ok(())
}

#[test]
fn config_env_uses_stdin_and_never_prints_secret_values() -> Result<(), Box<dyn std::error::Error>>
{
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-env-command-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state = home.0.join("native-state");
    let initial = b"# keep\nOTHER=one\nLOCAL_API_KEY=old\n";
    let native_env_file = state.join("config/.a0lite/.env");
    std::fs::create_dir_all(native_env_file.parent().unwrap())?;
    std::fs::write(&native_env_file, initial)?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["config", "env", "set", "LOCAL_API_KEY", "--stdin"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state)
        .env_remove("A0LITE_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .expect("secret stdin is piped")
        .write_all(b"secret-value\n")?;
    let set = child.wait_with_output()?;
    assert!(
        set.status.success(),
        "{}",
        String::from_utf8_lossy(&set.stderr)
    );
    assert!(!String::from_utf8_lossy(&set.stdout).contains("secret-value"));
    let expected = b"# keep\nOTHER=one\nLOCAL_API_KEY=secret-value\n";
    assert_eq!(std::fs::read(&native_env_file)?, expected);

    let reference_home = home.0.join("reference-home");
    // set_env writes to paths.personal(), the global personal config root.
    let reference_env_file = reference_home.join(".a0lite/config/.a0lite/.env");
    std::fs::create_dir_all(reference_env_file.parent().unwrap())?;
    std::fs::write(&reference_env_file, initial)?;
    let reference = Command::new("python3")
        .args([
            "-B",
            "-c",
            "from core import config; config.set_env('LOCAL_API_KEY', 'secret-value')",
        ])
        .current_dir(&home.0)
        .env("HOME", &reference_home)
        .env("A0LITE_HOME", reference_home.join(".a0lite"))
        .env(
            "PYTHONPATH",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
        )
        .output()?;
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    assert_eq!(
        std::fs::read(&native_env_file)?,
        std::fs::read(&reference_env_file)?
    );

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env(
                "CAFFEINE_INSTALL_ROOT",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
            )
            .env_remove("A0LITE_HOME")
            .output()
    };
    let show = run(&["config", "env", "show"])?;
    let shown: serde_json::Value = serde_json::from_slice(&show.stdout)?;
    assert_eq!(shown["environment"]["LOCAL_API_KEY"], "[redacted]");
    assert!(!String::from_utf8_lossy(&show.stdout).contains("secret-value"));
    let get = run(&["config", "env", "get", "LOCAL_API_KEY"])?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&get.stdout)?["value"],
        "[redacted]"
    );
    let forget = run(&["config", "env", "forget", "LOCAL_API_KEY"])?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&forget.stdout)?["removed"],
        true
    );
    assert!(!std::fs::read_to_string(native_env_file)?.contains("LOCAL_API_KEY"));
    Ok(())
}

#[test]
fn provider_and_model_selection_validate_and_persist_as_one_config_update()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-provider-selection-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state = home.0.join("native-state");
    let config = state.join("config/.a0lite/config.json");
    std::fs::create_dir_all(config.parent().unwrap())?;
    std::fs::write(
        &config,
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"old-model",
            "providers":{
                "fixture":{"url":"http://127.0.0.1:1/v1","key":"$FIXTURE_KEY"},
                "next":{"url":"http://127.0.0.1:2/v1"}
            }
        }))?,
    )?;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env_remove("A0LITE_HOME")
            .output()
    };

    let provider = run(&["provider", "next"])?;
    assert!(
        provider.status.success(),
        "{}",
        String::from_utf8_lossy(&provider.stderr)
    );
    assert_eq!(String::from_utf8(provider.stdout)?, "next\n");
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    assert_eq!(stored["provider"], "next");
    assert_eq!(stored["model"], "");
    assert_eq!(stored["providers"]["next"]["key"], "$NEXT_API_KEY");
    assert_eq!(stored["providers"]["fixture"]["key"], "$FIXTURE_KEY");

    let model = run(&["model", "arbitrary-model-id"])?;
    assert!(model.status.success());
    assert_eq!(String::from_utf8(model.stdout)?, "arbitrary-model-id\n");
    let current = run(&["model"])?;
    assert_eq!(String::from_utf8(current.stdout)?, "arbitrary-model-id\n");
    let unknown = run(&["provider", "missing"])?;
    assert_eq!(unknown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("Error[unknown_provider]"));
    Ok(())
}

#[test]
fn ask_jsonl_reports_missing_credentials_as_a_machine_error_event()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-ask-error-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    let config = home.0.join(".caffeine-cli/config/.a0lite");
    std::fs::create_dir_all(&config)?;
    std::fs::write(
        config.join("config.json"),
        r#"{"provider":"fixture","model":"test-model","providers":{"fixture":{"url":"http://127.0.0.1:1/v1","key":"$MISSING_FIXTURE_KEY"}}}"#,
    )?;
    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "--jsonl", "hello"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .env_remove("MISSING_FIXTURE_KEY")
        .current_dir(&home.0)
        .output()?;

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let event: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(event["type"], "error");
    assert_eq!(event["code"], "missing_credential");
    assert_eq!(event["retryable"], false);
    assert!(
        event["message"]
            .as_str()
            .unwrap()
            .contains("MISSING_FIXTURE_KEY")
    );
    Ok(())
}

#[test]
fn session_routing_fails_explicitly() -> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-session-routing-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let output = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["--session=existing", "models", "--json"])
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join(".caffeine-cli"))
        .current_dir(&home.0)
        .output()?;

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Error[session_routing_not_implemented]")
    );
    Ok(())
}

#[test]
fn config_roots_match_python_precedence_and_project_trust() -> Result<(), Box<dyn std::error::Error>>
{
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let home = TempHome(std::env::temp_dir().join(format!(
        "a0lite-roots-parity-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join(".a0lite");
    let work = home.0.join("work");
    let project = work.join("project with spaces");
    let shared_project = project.join(".a0lite");
    let shared_parent = work.join(".a0lite");
    let personal_project = state_home.join("config/work/project with spaces/.a0lite");
    let global = state_home.join("config/.a0lite");
    for folder in [
        &project,
        &shared_project,
        &shared_parent,
        &personal_project,
        &global,
        &repository.join("a0lite"),
    ] {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(
        shared_project.join("config.json"),
        r#"{"model":"project","params":{"temperature":0.2}}"#,
    )?;
    std::fs::write(
        personal_project.join("config.json"),
        r#"{"model":"personal","params":{"top_p":0.8}}"#,
    )?;
    std::fs::write(
        shared_project.join(".env"),
        "export API_KEY=\"project secret\"\n",
    )?;
    std::fs::write(personal_project.join(".env"), "API_KEY=personal-secret\n")?;
    std::fs::write(project.join("AGENTS.md"), "")?;

    let mut trust = serde_json::Map::new();
    trust.insert(
        project.to_string_lossy().into_owned(),
        serde_json::Value::Bool(true),
    );
    trust.insert(
        work.to_string_lossy().into_owned(),
        serde_json::Value::Bool(true),
    );
    std::fs::write(
        state_home.join("trust.json"),
        serde_json::Value::Object(trust.clone()).to_string(),
    )?;

    let native_paths = caffeine_cli::paths::Paths::new(
        home.0.clone(),
        state_home.clone(),
        repository.join("a0lite"),
    );
    let native_roots = native_paths.roots(&project, &trust, false)?;
    let native_config = caffeine_cli::config::load(&native_roots)?;

    let python_path = serde_json::to_string(&repository.join("a0lite").to_string_lossy())?;
    let script = format!(
        "import json,sys; sys.path.insert(0,{python_path}); from core import paths,config; config.update(); print(json.dumps({{'roots':[str(path) for path in paths.roots()],'settings':config.load(),'env':config.env()}}))"
    );
    let reference = Command::new("python3")
        .args(["-B", "-c", &script])
        .current_dir(&project)
        .env("HOME", &home.0)
        .env("A0LITE_HOME", &state_home)
        .env_remove("A0LITE_SESSION")
        .output()?;
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    let reference_result: serde_json::Value = serde_json::from_slice(&reference.stdout)?;
    let reference_roots: Vec<String> = reference_result["roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| path.as_str().unwrap().to_owned())
        .collect();
    let native_roots_text: Vec<String> = native_roots
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();

    assert_eq!(native_roots_text, reference_roots);
    assert_eq!(
        serde_json::Value::Object(native_config.settings),
        reference_result["settings"]
    );
    assert_eq!(
        serde_json::to_value(native_config.environment)?,
        reference_result["env"]
    );
    Ok(())
}

#[test]
fn relocated_binary_uses_executable_relative_resources() -> Result<(), Box<dyn std::error::Error>> {
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-relocated-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let release = home.0.join("release");
    let elsewhere = home.0.join("elsewhere");
    std::fs::create_dir_all(release.join("a0lite"))?;
    std::fs::create_dir_all(&elsewhere)?;
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_caffeine"));
    let name = executable.file_name().ok_or("binary has no file name")?;
    std::fs::copy(executable, release.join(name))?;
    std::fs::copy(
        repository.join("a0lite/config.json"),
        release.join("a0lite/config.json"),
    )?;
    let output = Command::new(release.join(name))
        .args(["config", "get", "/providers/openai/url"])
        .current_dir(&elsewhere)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join("state"))
        .env_remove("CAFFEINE_INSTALL_ROOT")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value["found"], true);
    assert_eq!(value["value"], "https://api.openai.com/v1");
    Ok(())
}

#[test]
fn failed_tool_turn_saves_matching_results_and_resumes() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;

    fn read_request(stream: &mut std::net::TcpStream) -> std::io::Result<serde_json::Value> {
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        serde_json::from_slice(&bytes[body_start..body_start + length])
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-failed-turn-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
        }))?,
    )?;
    let server = std::thread::spawn(move || -> std::io::Result<Vec<serde_json::Value>> {
        let mut requests = Vec::new();
        for tool_call in [true, false] {
            let (mut stream, _) = listener.accept()?;
            requests.push(read_request(&mut stream)?);
            let response = if tool_call {
                concat!(
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"terminal\",\"arguments\":\"{\\\"command\\\":\\\"printf hit\\\"}\"}}]}}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_owned()
            } else {
                "data: {\"choices\":[{\"delta\":{\"content\":\"recovered\"}}]}\n\ndata: [DONE]\n\n"
                    .to_owned()
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(requests)
    });

    let run_chat = |args: &[&str], input: &[u8]| -> std::io::Result<Output> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state_home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().expect("piped stdin").write_all(input)?;
        child.wait_with_output()
    };

    let first = run_chat(&["chat", "--jsonl"], b"run a tool\n")?;
    assert_eq!(first.status.code(), Some(1));
    let first_events = String::from_utf8(first.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let id = first_events[0]["id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let history_path = state_home.join("chats").join(&id).join("messages.jsonl");
    let history: Vec<serde_json::Value> = std::fs::read_to_string(&history_path)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    let assistant = history
        .iter()
        .find(|message| message["role"] == "assistant" && message.get("tool_calls").is_some())
        .expect("assistant tool call was saved");
    let call_id = assistant["tool_calls"][0]["id"].as_str().unwrap();
    assert!(history.iter().any(|message| {
        message["role"] == "tool"
            && message["tool_call_id"] == call_id
            && message["content"].as_str().unwrap().contains("denied")
    }));

    let resumed = run_chat(&["chat", "--jsonl", &id], b"hello\n/exit\n")?;
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let requests = server.join().expect("fixture server panicked")?;
    assert_eq!(requests.len(), 2);
    let saved: Vec<serde_json::Value> = std::fs::read_to_string(&history_path)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        saved
            .iter()
            .any(|message| message["content"] == "recovered")
    );
    assert!(
        requests[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["role"] == "tool" && message["tool_call_id"] == call_id)
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn cancellation_interrupts_a_stalled_provider_request() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-cancel-provider-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
        }))?,
    )?;
    let (connected_tx, connected_rx) = mpsc::channel();
    let _server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut chunk = [0; 2048];
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..count]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length:")?
                            .trim()
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if let Some(index) = request.windows(4).position(|w| w == b"\r\n\r\n")
                    && request.len() >= index + 4 + length
                {
                    break;
                }
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        )?;
        stream.flush()?;
        let _ = connected_tx.send(());
        std::thread::sleep(Duration::from_secs(5));
        Ok(())
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["ask", "wait for the fixture"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    connected_rx.recv_timeout(Duration::from_secs(2))?;
    let started = Instant::now();
    let killed = Command::new("/bin/kill")
        .args(["-INT", &child.id().to_string()])
        .status()?;
    assert!(killed.success());
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return Err("cancelled ask did not stop promptly".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(status.code(), Some(130));
    assert!(started.elapsed() < Duration::from_secs(2));
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_string(&mut stderr)?;
    assert!(stderr.contains("Error[cancelled]"), "{stderr}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn cancellation_stops_a_terminal_tool_and_saves_its_result()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-cancel-tool-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture", "model":"test-model", "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
        }))?,
    )?;
    let (sent_tx, sent_rx) = mpsc::channel();
    let _server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut request = Vec::new();
        let mut chunk = [0; 2048];
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..count]);
            if let Some(index) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request[..index]).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length:")?
                            .trim()
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if request.len() >= index + 4 + length {
                    break;
                }
            }
        }
        let response = concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"terminal\",\"arguments\":\"{\\\"command\\\":\\\"sleep 30\\\"}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        );
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        )?;
        let _ = sent_tx.send(());
        Ok(())
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["chat", "--tools", "--jsonl"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"run the long command\n")?;
    let stdout = child.stdout.take().expect("stdout");
    let (line_tx, line_rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    sent_rx.recv_timeout(Duration::from_secs(2))?;
    let mut lines = Vec::new();
    let mut saw_tool_start = false;
    let start_deadline = Instant::now() + Duration::from_secs(3);
    while !saw_tool_start {
        let remaining = start_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            return Err("terminal tool did not start".into());
        }
        let line = line_rx.recv_timeout(remaining)?;
        if line.contains("\"type\":\"tool_start\"") {
            saw_tool_start = true;
        }
        lines.push(line);
    }
    let started = Instant::now();
    assert!(
        Command::new("/bin/kill")
            .args(["-INT", &child.id().to_string()])
            .status()?
            .success()
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return Err("cancelled tool turn did not stop promptly".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(status.code(), Some(130));
    assert!(started.elapsed() < Duration::from_secs(3));
    let _ = reader.join();
    while let Ok(line) = line_rx.try_recv() {
        lines.push(line);
    }
    let events: Vec<serde_json::Value> = lines
        .iter()
        .map(|line| serde_json::from_str(line))
        .collect::<Result<Vec<_>, _>>()?;
    let id = events[0]["id"].as_str().expect("session id");
    let history: Vec<serde_json::Value> =
        std::fs::read_to_string(state_home.join("chats").join(id).join("messages.jsonl"))?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<_>, _>>()?;
    let assistant = history
        .iter()
        .find(|message| message["role"] == "assistant" && message.get("tool_calls").is_some())
        .expect("assistant tool call");
    let call_id = assistant["tool_calls"][0]["id"].as_str().unwrap();
    assert!(history.iter().any(|message| {
        message["role"] == "tool"
            && message["tool_call_id"] == call_id
            && message["content"]
                .as_str()
                .unwrap()
                .contains("command interrupted")
    }));
    Ok(())
}

#[test]
fn local_api_requires_auth_and_runs_session_turns() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::Stdio;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-api-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("native-state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"model-1",
            "providers":{"fixture":{"url":endpoint,"key":"fixture-token","models":{"model-1":{"body":{}}}}}
        }))?,
    )?;
    let (provider_waiting_tx, provider_waiting_rx) = std::sync::mpsc::channel();
    let (provider_closed_tx, provider_closed_rx) = std::sync::mpsc::channel();
    let (provider_bodies_tx, provider_bodies_rx) = std::sync::mpsc::channel();
    let provider = std::thread::spawn(move || -> std::io::Result<()> {
        for answer in [
            "api answer",
            "isolated answer",
            "stateless answer",
            "wait for stateless cancellation",
            "wait for cancellation",
        ] {
            let (mut stream, _) = listener.accept()?;
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 2048];
            let body_start;
            loop {
                let count = stream.read(&mut chunk)?;
                if count == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "request ended early",
                    ));
                }
                bytes.extend_from_slice(&chunk[..count]);
                if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                    body_start = index + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
            let length = headers
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")?
                        .trim()
                        .parse::<usize>()
                        .ok()
                })
                .unwrap_or(0);
            while bytes.len() < body_start + length {
                let count = stream.read(&mut chunk)?;
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..count]);
            }
            provider_bodies_tx
                .send(bytes[body_start..body_start + length].to_vec())
                .map_err(std::io::Error::other)?;
            if answer.starts_with("wait for ") {
                provider_waiting_tx
                    .send(())
                    .expect("test receiver remains open");
                stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
                let mut byte = [0u8; 1];
                if stream.read(&mut byte)? != 0 {
                    return Err(std::io::Error::other(
                        "provider request stayed open after cancellation",
                    ));
                }
                provider_closed_tx
                    .send(answer.to_owned())
                    .expect("test receiver remains open");
                if answer == "wait for cancellation" {
                    return Ok(());
                }
                continue;
            }
            let response = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{answer}\"}}}}]}}\n\ndata: [DONE]\n\n"
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(())
    });
    let token = "test-api-token-0123456789";
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["serve", "--port", "0"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env(
            "CAFFEINE_INSTALL_ROOT",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
        )
        .env("CAFFEINE_API_TOKEN", token)
        .env_remove("A0LITE_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("server stdout is piped");
    let mut lines = BufReader::new(stdout);
    let mut startup = String::new();
    lines.read_line(&mut startup)?;
    let address = startup
        .trim()
        .strip_prefix("Caffeine API: http://")
        .ok_or_else(|| format!("unexpected startup line: {startup:?}"))?
        .to_owned();

    fn json_string_field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
        let marker = format!("\"{key}\":\"");
        body.split_once(&marker)?
            .1
            .split_once('"')
            .map(|(value, _)| value)
    }

    let request = |method: &str,
                   path: &str,
                   bearer: Option<&str>,
                   body: Option<&serde_json::Value>|
     -> Result<(u16, String), Box<dyn std::error::Error>> {
        let mut stream = TcpStream::connect(&address)?;
        let body = body
            .map(serde_json::to_vec)
            .transpose()?
            .unwrap_or_default();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        )?;
        if let Some(token) = bearer {
            write!(stream, "Authorization: Bearer {token}\r\n")?;
        }
        write!(stream, "\r\n")?;
        stream.write_all(&body)?;
        stream.flush()?;
        const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
        let mut response = Vec::new();
        stream
            .take((MAX_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut response)?;
        if response.len() > MAX_RESPONSE_BYTES {
            return Err("API test response exceeded the 1 MiB limit".into());
        }
        let split = response
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .ok_or("malformed HTTP response")?;
        let head = String::from_utf8_lossy(&response[..split]);
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .ok_or("missing HTTP status")?;
        let body = String::from_utf8(response[split + 4..].to_vec())?;
        Ok((status, body))
    };

    let (status, _) = request("GET", "/v1/status", None, None)?;
    assert_eq!(status, 401);
    let (status, value) = request("GET", "/v1/status", Some(token), None)?;
    assert_eq!(status, 200);
    assert!(value.contains("\"api\":true"));
    let (status, created) = request("POST", "/v1/sessions", Some(token), None)?;
    assert_eq!(status, 200);
    let session_id = json_string_field(&created, "id").ok_or("missing session id")?;
    let (status, turned) = request(
        "POST",
        &format!("/v1/sessions/{session_id}/turns"),
        Some(token),
        Some(&serde_json::json!({"text":"alpha-session-private-marker"})),
    )?;
    assert_eq!(status, 200);
    assert!(turned.contains("\"text\":\"api answer\""));
    let first_provider_body = provider_bodies_rx.recv_timeout(std::time::Duration::from_secs(2))?;
    let first_provider_body = String::from_utf8(first_provider_body)?;
    assert!(first_provider_body.contains("alpha-session-private-marker"));
    let (status, stored) = request(
        "GET",
        &format!("/v1/sessions/{session_id}"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(stored.contains("\"role\":\"assistant\""));
    let (status, listed) = request("GET", "/v1/sessions", Some(token), None)?;
    assert_eq!(status, 200);
    assert!(listed.contains(&format!("\"id\":\"{session_id}\"")));
    let (status, second_created) = request("POST", "/v1/sessions", Some(token), None)?;
    assert_eq!(status, 200);
    let second_session_id =
        json_string_field(&second_created, "id").ok_or("missing second session id")?;
    let (status, second_turn) = request(
        "POST",
        &format!("/v1/sessions/{second_session_id}/turns"),
        Some(token),
        Some(&serde_json::json!({"text":"beta-session-private-marker"})),
    )?;
    assert_eq!(status, 200);
    assert!(second_turn.contains("\"text\":\"isolated answer\""));
    let second_provider_body =
        provider_bodies_rx.recv_timeout(std::time::Duration::from_secs(2))?;
    let second_provider_body = String::from_utf8(second_provider_body)?;
    assert!(second_provider_body.contains("beta-session-private-marker"));
    assert!(
        !second_provider_body.contains("alpha-session-private-marker"),
        "session A history leaked into session B provider request"
    );
    let (status, first_history) = request(
        "GET",
        &format!("/v1/sessions/{session_id}"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(first_history.contains("alpha-session-private-marker"));
    assert!(!first_history.contains("beta-session-private-marker"));
    let (status, second_history) = request(
        "GET",
        &format!("/v1/sessions/{second_session_id}"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(second_history.contains("beta-session-private-marker"));
    assert!(!second_history.contains("alpha-session-private-marker"));
    let (status, stateless) = request(
        "POST",
        "/v1/turns/stateless-success-1",
        Some(token),
        Some(&serde_json::json!({"text":"one shot"})),
    )?;
    assert_eq!(status, 200);
    assert!(stateless.contains("\"text\":\"stateless answer\""));
    assert!(stateless.contains("\"id\":\"stateless-success-1\""));
    let (status, denied) = request(
        "POST",
        "/v1/turn",
        Some(token),
        Some(&serde_json::json!({"text":"x","tools":true})),
    )?;
    assert_eq!(status, 403);
    assert!(denied.contains("\"code\":\"tool_execution_disabled\""));

    let request_id = "stateless-cancel-check";
    let body = serde_json::to_vec(&serde_json::json!({"text":"cancel stateless turn"}))?;
    let mut stateless_client = TcpStream::connect(&address)?;
    write!(
        stateless_client,
        "POST /v1/turns/{request_id} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    stateless_client.write_all(&body)?;
    stateless_client.flush()?;
    provider_waiting_rx.recv_timeout(std::time::Duration::from_secs(3))?;
    let (status, duplicate) = request(
        "POST",
        &format!("/v1/turns/{request_id}"),
        Some(token),
        Some(&serde_json::json!({"text":"duplicate request ID"})),
    )?;
    assert_eq!(status, 409);
    assert!(duplicate.contains("\"code\":\"request_busy\""));
    let (status, cancelled) = request(
        "POST",
        &format!("/v1/turns/{request_id}/cancel"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(cancelled.contains("\"cancel_requested\":true"));
    let mut response = Vec::new();
    stateless_client.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    stateless_client.read_to_end(&mut response)?;
    let response = String::from_utf8(response)?;
    assert!(response.starts_with("HTTP/1.1 408"), "{response}");
    assert!(response.contains("\"code\":\"cancelled\""));
    assert_eq!(
        provider_closed_rx.recv_timeout(std::time::Duration::from_secs(3))?,
        "wait for stateless cancellation"
    );
    let (status, idle_cancel) = request(
        "POST",
        &format!("/v1/turns/{request_id}/cancel"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 409);
    assert!(idle_cancel.contains("\"code\":\"request_not_running\""));

    let (status, cancel_session) = request("POST", "/v1/sessions", Some(token), None)?;
    assert_eq!(status, 200);
    let cancel_id = json_string_field(&cancel_session, "id").ok_or("missing cancel session id")?;
    let body = serde_json::to_vec(&serde_json::json!({"text":"cancel this request"}))?;
    let mut client = TcpStream::connect(&address)?;
    write!(
        client,
        "POST /v1/sessions/{cancel_id}/turns HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    client.write_all(&body)?;
    client.flush()?;
    provider_waiting_rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|error| format!("provider did not receive the cancellable turn: {error}"))?;
    let (status, duplicate_session_turn) = request(
        "POST",
        &format!("/v1/sessions/{cancel_id}/turns"),
        Some(token),
        Some(&serde_json::json!({"text":"duplicate session turn"})),
    )?;
    assert_eq!(status, 409);
    assert!(duplicate_session_turn.contains("\"code\":\"session_busy\""));
    let (status, second_active) = request("POST", "/v1/sessions", Some(token), None)?;
    assert_eq!(status, 200);
    let second_active_id = json_string_field(&second_active, "id").ok_or("missing session id")?;
    let second_body = serde_json::to_vec(&serde_json::json!({"text":"second active session"}))?;
    let mut second_client = TcpStream::connect(&address)?;
    write!(
        second_client,
        "POST /v1/sessions/{second_active_id}/turns HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        second_body.len()
    )?;
    second_client.write_all(&second_body)?;
    second_client.flush()?;
    let cancellation_deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut second_cancelled = false;
    while std::time::Instant::now() < cancellation_deadline {
        let (status, body) = request(
            "POST",
            &format!("/v1/sessions/{second_active_id}/cancel"),
            Some(token),
            None,
        )?;
        if status == 200 {
            second_cancelled = true;
            assert!(body.contains("\"cancel_requested\":true"));
            break;
        }
        assert_eq!(status, 409);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(
        second_cancelled,
        "second session turn did not become cancellable"
    );
    second_client.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    let mut second_response = Vec::new();
    second_client.read_to_end(&mut second_response)?;
    assert!(String::from_utf8(second_response)?.starts_with("HTTP/1.1 408"));
    assert!(
        provider_closed_rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_err(),
        "canceling session B closed the provider request for session A"
    );
    let (status, first_cancelled) = request(
        "POST",
        &format!("/v1/sessions/{cancel_id}/cancel"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(first_cancelled.contains("\"cancel_requested\":true"));
    client.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    let mut first_response = Vec::new();
    client.read_to_end(&mut first_response)?;
    assert!(String::from_utf8(first_response)?.starts_with("HTTP/1.1 408"));
    assert_eq!(
        provider_closed_rx.recv_timeout(std::time::Duration::from_secs(3))?,
        "wait for cancellation"
    );
    let mut cancelled_session = None;
    for _ in 0..60 {
        if let Ok((200, body)) = request(
            "GET",
            &format!("/v1/sessions/{cancel_id}"),
            Some(token),
            None,
        ) {
            cancelled_session = Some(body);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let (status, removed) = request(
        "DELETE",
        &format!("/v1/sessions/{session_id}"),
        Some(token),
        None,
    )?;
    assert_eq!(status, 200);
    assert!(removed.contains("\"ok\":true"));

    child.kill()?;
    let _ = child.wait();
    provider.join().expect("provider fixture panicked")?;
    let cancelled_session =
        cancelled_session.ok_or("API session stayed locked after disconnect")?;
    let cancelled_session: serde_json::Value = serde_json::from_str(&cancelled_session)?;
    assert_eq!(cancelled_session["messages"].as_array().unwrap().len(), 2);
    Ok(())
}

#[cfg(unix)]
fn run_api_tool_cancellation(cancel_through_api: bool) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::Stdio;
    use std::time::Duration;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-api-tool-cancel-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state_home = home.0.join("native-state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let provider_listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", provider_listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"model-1",
            "providers":{"fixture":{"url":endpoint,"key":"fixture-token"}}
        }))?,
    )?;

    let shell_pid = home.0.join("shell.pid");
    let child_pid = home.0.join("child.pid");
    let command = format!(
        "printf '%s' $$ > '{}'; sleep 30 & printf '%s' $! > '{}'; wait",
        shell_pid.display(),
        child_pid.display()
    );
    let arguments = serde_json::to_string(&serde_json::json!({"command":command}))?;
    let call = serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"cancel-tool-1","type":"function","function":{"name":"terminal","arguments":arguments}}]}}]});
    let events = format!("data: {call}\n\ndata: [DONE]\n\n");
    let provider = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = provider_listener.accept()?;
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request body ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}",
            events.len()
        )?;
        Ok(())
    });

    let token = "test-api-token-0123456789";
    let child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["serve", "--port", "0", "--allow-tools"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .env(
            "CAFFEINE_INSTALL_ROOT",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
        )
        .env("CAFFEINE_API_TOKEN", token)
        .env_remove("A0LITE_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut child = KillOnDrop(child);
    let stdout = child.0.stdout.take().expect("server stdout is piped");
    let mut lines = BufReader::new(stdout);
    let mut startup = String::new();
    lines.read_line(&mut startup)?;
    let address = startup
        .trim()
        .strip_prefix("Caffeine API: http://")
        .ok_or_else(|| format!("unexpected startup line: {startup:?}"))?
        .to_owned();
    let request = |method: &str,
                   path: &str,
                   body: Option<&serde_json::Value>|
     -> Result<(u16, String), Box<dyn std::error::Error>> {
        let mut stream = TcpStream::connect(&address)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let body = body
            .map(serde_json::to_vec)
            .transpose()?
            .unwrap_or_default();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )?;
        stream.write_all(&body)?;
        stream.flush()?;
        let mut response = Vec::new();
        const RESPONSE_LIMIT: usize = 1024 * 1024;
        stream
            .take((RESPONSE_LIMIT + 1) as u64)
            .read_to_end(&mut response)?;
        if response.len() > RESPONSE_LIMIT {
            return Err("API test response exceeded the 1 MiB limit".into());
        }
        let split = response
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .ok_or("malformed API response")?;
        let head = String::from_utf8_lossy(&response[..split]);
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .ok_or("missing API response status")?;
        Ok((status, String::from_utf8(response[split + 4..].to_vec())?))
    };
    let (status, created) = request("POST", "/v1/sessions", None)?;
    assert_eq!(status, 200);
    let session_id = created
        .split_once("\"id\":\"")
        .and_then(|(_, rest)| rest.split_once('"').map(|(id, _)| id))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        .ok_or("missing session id")?;
    let (status, not_running) =
        request("POST", &format!("/v1/sessions/{session_id}/cancel"), None)?;
    assert_eq!(status, 409);
    assert!(not_running.contains("\"session_not_running\""));
    let body = serde_json::to_vec(&serde_json::json!({"text":"run the long tool","tools":true}))?;
    let mut client = TcpStream::connect(&address)?;
    write!(
        client,
        "POST /v1/sessions/{session_id}/turns HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    client.write_all(&body)?;
    client.flush()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !child_pid.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let tool_started = shell_pid.exists() && child_pid.exists();
    if cancel_through_api {
        let (status, cancelled) =
            request("POST", &format!("/v1/sessions/{session_id}/cancel"), None)?;
        assert_eq!(status, 200);
        assert!(cancelled.contains("\"cancel_requested\":true"));
    } else {
        client.shutdown(std::net::Shutdown::Both)?;
    }

    let mut unlocked = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Ok((200, _)) = request("GET", &format!("/v1/sessions/{session_id}"), None) {
            unlocked = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let pids = [shell_pid, child_pid]
        .into_iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|pid| pid.parse::<u32>().ok())
        .collect::<Vec<_>>();
    let alive = pids.iter().any(|pid| {
        Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .is_ok_and(|output| {
                let status = String::from_utf8_lossy(&output.stdout);
                output.status.success()
                    && !status.trim().is_empty()
                    && !status.trim().starts_with('Z')
            })
    });
    drop(client);
    drop(child);
    provider.join().expect("provider fixture panicked")?;

    assert!(
        tool_started,
        "API did not start the shell and child process"
    );
    assert!(
        unlocked,
        "API session stayed locked after turn cancellation"
    );
    assert_eq!(pids.len(), 2, "tool PID files were not written");
    assert!(!alive, "API turn cancellation left a tool process running");
    Ok(())
}

#[cfg(unix)]
#[test]
fn api_disconnect_terminates_tool_process_and_releases_session()
-> Result<(), Box<dyn std::error::Error>> {
    run_api_tool_cancellation(false)
}

#[cfg(unix)]
#[test]
fn api_cancel_endpoint_terminates_tool_and_releases_session()
-> Result<(), Box<dyn std::error::Error>> {
    run_api_tool_cancellation(true)
}

#[cfg(unix)]
#[test]
fn api_server_exits_cleanly_on_sigint_and_sigterm() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::time::Duration;

    for signal in ["INT", "TERM"] {
        let home = TempHome(std::env::temp_dir().join(format!(
            "caffeine-api-shutdown-{}-{signal}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        )));
        std::fs::create_dir_all(&home.0)?;
        let child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(["serve", "--port", "0"])
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", home.0.join("state"))
            .env("CAFFEINE_API_TOKEN", "test-api-token-0123456789")
            .env_remove("A0LITE_HOME")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut child = KillOnDrop(child);
        let stdout = child.0.stdout.take().expect("server stdout is piped");
        let mut lines = BufReader::new(stdout);
        let mut startup = String::new();
        lines.read_line(&mut startup)?;
        assert!(startup.starts_with("Caffeine API: http://"));
        let sent = Command::new("/bin/kill")
            .arg(format!("-{signal}"))
            .arg(child.0.id().to_string())
            .status()?;
        assert!(sent.success(), "could not send SIG{signal} to API child");

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let status = loop {
            if let Some(status) = child.0.try_wait()? {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(
            status.is_some_and(|status| status.success()),
            "API server did not exit successfully after SIG{signal}"
        );
    }
    Ok(())
}

#[test]
fn api_connection_limit_recovers_after_clients_disconnect() -> Result<(), Box<dyn std::error::Error>>
{
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;
    use std::process::Stdio;
    use std::time::Duration;

    const CONNECTION_LIMIT: usize = 32;
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-api-capacity-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .args(["serve", "--port", "0"])
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", home.0.join("state"))
        .env("CAFFEINE_API_TOKEN", "test-api-token-0123456789")
        .env_remove("A0LITE_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut child = KillOnDrop(child);
    let stdout = child.0.stdout.take().expect("server stdout is piped");
    let mut lines = BufReader::new(stdout);
    let mut startup = String::new();
    lines.read_line(&mut startup)?;
    let address = startup
        .trim()
        .strip_prefix("Caffeine API: http://")
        .ok_or_else(|| format!("unexpected startup line: {startup:?}"))?;

    let mut held = Vec::with_capacity(CONNECTION_LIMIT);
    for _ in 0..CONNECTION_LIMIT {
        let mut stream = TcpStream::connect(address)?;
        stream.write_all(b"GET /v1/status HTTP/1.1\r\nHost: hold")?;
        held.push(stream);
    }
    std::thread::sleep(Duration::from_millis(250));

    let overflow = TcpStream::connect(address)?;
    overflow.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut response = String::new();
    BufReader::new(overflow).read_line(&mut response)?;
    assert!(
        response.starts_with("HTTP/1.1 503 "),
        "the 33rd active connection should be rejected, got {response:?}"
    );

    drop(held);
    std::thread::sleep(Duration::from_millis(150));
    let mut recovered = TcpStream::connect(address)?;
    recovered.set_read_timeout(Some(Duration::from_secs(2)))?;
    recovered.write_all(
        b"GET /v1/status HTTP/1.1\r\nHost: recovered\r\nAuthorization: Bearer test-api-token-0123456789\r\nConnection: close\r\n\r\n",
    )?;
    let mut response = String::new();
    BufReader::new(recovered).read_line(&mut response)?;
    assert!(
        response.starts_with("HTTP/1.1 200 "),
        "API did not recover after clients disconnected: {response:?}"
    );
    Ok(())
}

#[test]
fn acp_stdio_initializes_resumes_and_streams_a_turn() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::process::Stdio;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-acp-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    std::fs::create_dir_all(&home.0)?;
    let state_home = home.0.join("native-state");
    let global = state_home.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"model-1",
            "providers":{"fixture":{"url":endpoint,"key":"fixture-token","models":{"model-1":{"body":{}}}}}
        }))?,
    )?;
    let provider = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        let response =
            "data: {\"choices\":[{\"delta\":{\"content\":\"acp answer\"}}]}\n\ndata: [DONE]\n\n";
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        )?;
        Ok(())
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_caffeine"))
        .arg("acp")
        .current_dir(&home.0)
        .env("HOME", &home.0)
        .env("CAFFEINE_HOME", &state_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = BufReader::new(child.stdout.take().expect("acp stdout is piped"));
    let send =
        |stdin: &mut std::process::ChildStdin, value: serde_json::Value| -> std::io::Result<()> {
            writeln!(stdin, "{value}")?;
            stdin.flush()
        };
    let read = |reader: &mut BufReader<std::process::ChildStdout>| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line.is_empty() {
            return Err("ACP closed stdout early".into());
        }
        Ok(serde_json::from_str(&line)?)
    };
    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
    )?;
    let initialized = read(&mut stdout)?;
    assert_eq!(initialized["id"], 1);
    assert_eq!(initialized["result"]["protocolVersion"], 1);
    assert_eq!(initialized["result"]["agentInfo"]["name"], "caffeine");

    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":home.0,"mcpServers":[]}}),
    )?;
    let opened = read(&mut stdout)?;
    let session_id = opened["result"]["sessionId"]
        .as_str()
        .ok_or("missing ACP session id")?
        .to_owned();
    assert_eq!(
        opened["result"]["configOptions"][0]["currentValue"],
        "fixture/model-1"
    );

    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({
            "jsonrpc":"2.0","id":3,"method":"session/prompt",
            "params":{"sessionId":session_id,"prompt":[{"type":"text","text":"hello acp"}]}
        }),
    )?;
    let mut saw_chunk = false;
    let response = loop {
        let message = read(&mut stdout)?;
        if message.get("method") == Some(&serde_json::json!("session/update")) {
            if message["params"]["update"]["sessionUpdate"] == "agent_message_chunk"
                && message["params"]["update"]["content"]["text"] == "acp answer"
            {
                saw_chunk = true;
            }
            continue;
        }
        if message.get("id") == Some(&serde_json::json!(3)) {
            break message;
        }
    };
    assert!(saw_chunk, "missing agent_message_chunk");
    assert_eq!(response["result"]["stopReason"], "end_turn");

    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({"jsonrpc":"2.0","id":4,"method":"session/resume","params":{"sessionId":session_id,"cwd":home.0}}),
    )?;
    let resumed = read(&mut stdout)?;
    assert_eq!(resumed["result"]["sessionId"], session_id);

    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({
            "jsonrpc":"2.0","id":5,"method":"session/set_config_option",
            "params":{"sessionId":session_id,"configId":"model","value":"fixture/model-1"}
        }),
    )?;
    let configured = read(&mut stdout)?;
    assert_eq!(
        configured["result"]["configOptions"][0]["currentValue"],
        "fixture/model-1"
    );

    let stdin = child.stdin.as_mut().expect("acp stdin is piped");
    send(
        stdin,
        serde_json::json!({"jsonrpc":"2.0","id":6,"method":"session/unknown","params":{}}),
    )?;
    let unknown = read(&mut stdout)?;
    assert_eq!(unknown["error"]["code"], -32601);

    drop(child.stdin.take());
    let mut trailing_stdout = String::new();
    stdout.read_to_string(&mut trailing_stdout)?;
    for line in trailing_stdout.lines() {
        let message: serde_json::Value = serde_json::from_str(line)?;
        assert_eq!(
            message["jsonrpc"], "2.0",
            "ACP stdout must contain JSON-RPC only"
        );
    }
    let status = child.wait()?;
    assert!(status.success(), "acp exited with {status}");
    provider.join().expect("provider fixture panicked")?;
    Ok(())
}

#[test]
fn ops_commands_manage_trust_plugins_init_cleanup_tips_and_info()
-> Result<(), Box<dyn std::error::Error>> {
    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-ops-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state = home.0.join("native-state");
    std::fs::create_dir_all(&home.0)?;
    std::fs::write(home.0.join("AGENTS.md"), "project instructions\n")?;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env_remove("A0LITE_HOME")
            .output()
    };
    let trusted = run(&["trust"])?;
    assert!(
        trusted.status.success(),
        "{}",
        String::from_utf8_lossy(&trusted.stderr)
    );
    assert!(String::from_utf8(trusted.stdout)?.contains("Trusted:"));
    let initialized = run(&["init", "shared"])?;
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    assert!(home.0.join(".a0lite/extensions").is_dir());
    assert!(home.0.join(".a0lite/skills").is_dir());
    let plugin = home.0.join(".a0lite/plugins/team/tool");
    std::fs::create_dir_all(&plugin)?;
    std::fs::write(
        plugin.join("plugin.json"),
        r#"{"name":"team/tool","version":"1.0.0","title":"Tool"}"#,
    )?;
    std::fs::write(
        home.0.join(".a0lite/tips.txt"),
        "First tip\nFirst   tip\nSecond tip\n",
    )?;
    std::fs::write(
        plugin.join("tool.py"),
        "@command(\"example\", \"Example\")\nimport pty\n",
    )?;
    let inspected: serde_json::Value = serde_json::from_slice(
        &run(&["plugins", "inspect", plugin.to_str().unwrap(), "--json"])?.stdout,
    )?;
    assert_eq!(inspected["python_files"], 1);
    assert_eq!(inspected["manual_review"], true);
    let listed = run(&["plugins", "list"])?;
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    assert!(String::from_utf8(listed.stdout)?.contains("team/tool"));
    let disabled = run(&["plugins", "off", "team/tool"])?;
    assert!(
        disabled.status.success(),
        "{}",
        String::from_utf8_lossy(&disabled.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&run(&["plugins", "--json"])?.stdout)?;
    assert_eq!(json["plugins"][0]["enabled"], false);
    let tips = run(&["tips"])?;
    assert!(
        tips.status.success(),
        "{}",
        String::from_utf8_lossy(&tips.stderr)
    );
    let tips_text = String::from_utf8(tips.stdout)?;
    assert!(tips_text.starts_with("First tip\nSecond tip\n"));
    assert_eq!(tips_text.matches("First tip").count(), 1);
    assert_eq!(tips_text.matches("Second tip").count(), 1);
    let info: serde_json::Value = serde_json::from_slice(&run(&["info", "--json"])?.stdout)?;
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["untrusted"].as_array().unwrap().is_empty());
    let untrusted = run(&["trust", "off"])?;
    assert!(untrusted.status.success());
    assert!(String::from_utf8(untrusted.stdout)?.contains("Not trusted:"));
    let chat = caffeine_cli::chat_store::Chat::create(&state, &home.0)?;
    let active = run(&["sessions"])?;
    assert!(active.status.success());
    assert_eq!(String::from_utf8(active.stdout)?.trim(), chat.id);
    drop(chat);
    let old_chat = caffeine_cli::chat_store::Chat::create(&state, &home.0)?;
    let old_id = old_chat.id.clone();
    drop(old_chat);
    let meta_file = state.join("chats").join(&old_id).join("meta.json");
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta_file)?)?;
    meta["updated_at"] = serde_json::json!(0);
    std::fs::write(&meta_file, serde_json::to_vec(&meta)?)?;
    let cleaned = run(&["cleanup", "1"])?;
    assert!(
        cleaned.status.success(),
        "{}",
        String::from_utf8_lossy(&cleaned.stderr)
    );
    assert!(
        caffeine_cli::chat_store::list_chats(&state)?
            .iter()
            .all(|chat| chat.id != old_id)
    );
    Ok(())
}

#[test]
fn context_and_compact_commands_manage_limits_and_history() -> Result<(), Box<dyn std::error::Error>>
{
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let home = TempHome(std::env::temp_dir().join(format!(
        "caffeine-context-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    let state = home.0.join("native-state");
    let global = state.join("config/.a0lite");
    std::fs::create_dir_all(&global)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/v1", listener.local_addr()?);
    std::fs::write(
        global.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "provider":"fixture",
            "model":"model-1",
            "providers":{"fixture":{"url":endpoint,"key":"fixture-token","models":{"model-1":{"body":{}}}}}
        }))?,
    )?;
    let provider = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 2048];
        let body_start;
        loop {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended early",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(index) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                body_start = index + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..body_start]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| {
                line.strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while bytes.len() < body_start + length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        let response = "data: {\"choices\":[{\"delta\":{\"content\":\"compact summary\"}}]}\n\ndata: [DONE]\n\n";
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        )?;
        Ok(())
    });
    let mut chat = caffeine_cli::chat_store::Chat::create(&state, &home.0)?;
    chat.messages
        .push(serde_json::json!({"role":"system","content":"system guidance"}));
    chat.messages
        .push(serde_json::json!({"role":"user","content":"old question"}));
    chat.messages
        .push(serde_json::json!({"role":"assistant","content":"old answer"}));
    chat.save()?;
    let id = chat.id.clone();
    drop(chat);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_caffeine"))
            .args(args)
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("CAFFEINE_HOME", &state)
            .env(
                "CAFFEINE_INSTALL_ROOT",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("a0lite"),
            )
            .env_remove("A0LITE_HOME")
            .output()
    };
    let compacted = run(&["compact", &id, "keep decisions"])?;
    assert!(
        compacted.status.success(),
        "{}",
        String::from_utf8_lossy(&compacted.stderr)
    );
    assert!(String::from_utf8(compacted.stdout)?.contains("Context compacted"));
    provider.join().expect("provider fixture panicked")?;
    let stored = caffeine_cli::chat_store::Chat::open(&state, &id)?;
    assert_eq!(stored.messages.len(), 2);
    assert_eq!(stored.messages[0]["role"], "system");
    assert_eq!(stored.messages[1]["role"], "user");
    assert!(
        stored.messages[1]["content"]
            .as_str()
            .unwrap()
            .contains("compact summary")
    );
    drop(stored);
    let limits = run(&["context", "100k", "150k"])?;
    assert!(
        limits.status.success(),
        "{}",
        String::from_utf8_lossy(&limits.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&run(&["context", "--json"])?.stdout)?;
    assert_eq!(json["compact"], 100_000);
    assert_eq!(json["limit"], 150_000);
    Ok(())
}
