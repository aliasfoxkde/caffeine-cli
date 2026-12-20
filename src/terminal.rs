use crate::cancellation::CancellationToken;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OUTPUT_LIMIT: usize = 64 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

pub fn run(command: &str) -> Result<String, String> {
    run_cancellable(command, &CancellationToken::new())
}

pub fn run_cancellable(command: &str, cancellation: &CancellationToken) -> Result<String, String> {
    run_with_timeout(command, COMMAND_TIMEOUT, cancellation)
}

fn run_with_timeout(
    command: &str,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<String, String> {
    #[cfg(windows)]
    let mut command_process = Command::new("cmd");
    #[cfg(windows)]
    command_process.args(["/C", command]);
    #[cfg(unix)]
    let mut command_process = {
        use std::os::unix::process::CommandExt;
        let mut process = Command::new("/bin/bash");
        process.args(["-lc", command]).process_group(0);
        process
    };

    let mut child = command_process
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start terminal command: {error}"))?;
    let stdout = child.stdout.take().ok_or("terminal stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("terminal stderr unavailable")?;
    let stdout_reader = thread::spawn(move || read_bounded(stdout));
    let stderr_reader = thread::spawn(move || read_bounded(stderr));
    let deadline = Instant::now() + timeout;
    let mut cancelled = false;
    let wait_result = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ok(false),
            Ok(None) if cancellation.is_cancelled() => {
                cancelled = true;
                terminate_tree(child.id());
                let _ = child.wait();
                break Ok(false);
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                terminate_tree(child.id());
                let _ = child.wait();
                break Ok(true);
            }
            Err(error) => {
                terminate_tree(child.id());
                let _ = child.wait();
                break Err(format!("could not wait for terminal command: {error}"));
            }
        }
    };
    let (output, output_truncated) = stdout_reader
        .join()
        .map_err(|_| "terminal stdout reader failed")?
        .map_err(|error| format!("terminal stdout read failed: {error}"))?;
    let (error, error_truncated) = stderr_reader
        .join()
        .map_err(|_| "terminal stderr reader failed")?
        .map_err(|error| format!("terminal stderr read failed: {error}"))?;
    let timed_out = wait_result?;
    if cancelled {
        return Err("operation cancelled".to_owned());
    }
    let status = child
        .try_wait()
        .map_err(|error| format!("could not read terminal exit status: {error}"))?;
    let mut result = String::new();
    if !output.is_empty() {
        result.push_str(&String::from_utf8_lossy(&output));
    }
    if !error.is_empty() {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str("stderr:\n");
        result.push_str(&String::from_utf8_lossy(&error));
    }
    if timed_out {
        result.push_str("\n[command timed out after 120 seconds; process was terminated]");
    } else if let Some(status) = status
        && !status.success()
    {
        result.push_str(&format!("\n[exit code {}]", status.code().unwrap_or(-1)));
    }
    if output_truncated || error_truncated {
        result.push_str("\n[output truncated at 64 KiB per stream]");
    }
    if result.is_empty() {
        result.push_str("[command completed with no output]");
    }
    Ok(result)
}

#[cfg(unix)]
fn terminate_tree(pid: u32) {
    let group = format!("-{pid}");
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--"])
        .arg(group)
        .status();
}

#[cfg(windows)]
fn terminate_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .status();
}

fn read_bounded(mut stream: impl Read) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut kept = Vec::with_capacity(OUTPUT_LIMIT);
    let mut truncated = false;
    let mut buffer = [0_u8; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Err(error) => return Err(error),
            Ok(count) => {
                let remaining = OUTPUT_LIMIT.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..count.min(remaining)]);
                truncated |= count > remaining;
            }
        }
    }
    Ok((kept, truncated))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::run;

    #[cfg(unix)]
    #[test]
    fn command_output_is_capped_and_exit_status_is_reported() {
        let output = run("printf '%70000s' ''").unwrap();
        assert!(output.len() < 66 * 1024);
        assert!(output.contains("output truncated at 64 KiB per stream"));
        assert!(run("exit 7").unwrap().contains("[exit code 7]"));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_terminates_the_shell_process_group() {
        let output = super::run_with_timeout(
            "sleep 30 & wait",
            std::time::Duration::from_millis(100),
            &super::CancellationToken::new(),
        )
        .unwrap();
        assert!(output.contains("command timed out"));
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_terminates_the_shell_process_group() {
        let cancellation = super::CancellationToken::new();
        let signal = cancellation.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            signal.cancel();
        });
        let result = super::run_cancellable("sleep 30 & wait", &cancellation);
        worker.join().unwrap();
        assert_eq!(result.unwrap_err(), "operation cancelled");
    }
}
