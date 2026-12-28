use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OUTPUT_LIMIT: usize = 64 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

pub fn run(command: &str, cancel: &crate::cancel::Token) -> Result<String, String> {
    run_with_timeout_and_cancel(command, COMMAND_TIMEOUT, || cancel.requested())
}

#[cfg(test)]
fn run_with_timeout(command: &str, timeout: Duration) -> Result<String, String> {
    run_with_timeout_and_cancel(command, timeout, || false)
}

fn run_with_timeout_and_cancel<F>(
    command: &str,
    timeout: Duration,
    cancelled: F,
) -> Result<String, String>
where
    F: Fn() -> bool,
{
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
    let wait_result = loop {
        if cancelled() {
            terminate_tree(child.id());
            let _ = child.wait();
            break Ok(WaitOutcome::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(_)) => break Ok(WaitOutcome::Exited),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                terminate_tree(child.id());
                let _ = child.wait();
                break Ok(WaitOutcome::TimedOut);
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
    let wait_outcome = wait_result?;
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
    match wait_outcome {
        WaitOutcome::TimedOut => {
            result.push_str("\n[command timed out after 120 seconds; process was terminated]");
        }
        WaitOutcome::Cancelled => {
            result.push_str("\n[command interrupted; process was terminated]");
        }
        WaitOutcome::Exited => {}
    }
    if wait_outcome == WaitOutcome::Exited
        && let Some(status) = status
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitOutcome {
    Exited,
    TimedOut,
    Cancelled,
}

#[cfg(unix)]
fn terminate_tree(pid: u32) {
    let group = format!("-{pid}");
    let _ = Command::new("/bin/kill")
        .args(["-TERM", "--"])
        .arg(&group)
        .status();
    thread::sleep(Duration::from_millis(200));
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
    use crate::cancel::Token;

    #[cfg(unix)]
    #[test]
    fn command_output_is_capped_and_exit_status_is_reported() {
        let cancel = Token::new();
        let output = run("printf '%70000s' ''", &cancel).unwrap();
        assert!(output.len() < 66 * 1024);
        assert!(output.contains("output truncated at 64 KiB per stream"));
        assert!(run("exit 7", &cancel).unwrap().contains("[exit code 7]"));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_terminates_the_shell_process_group() {
        let output =
            super::run_with_timeout("sleep 30 & wait", std::time::Duration::from_millis(100))
                .unwrap();
        assert!(output.contains("command timed out"));
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_terminates_the_shell_process_group() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            flag.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        let output = super::run_with_timeout_and_cancel(
            "sleep 30 & wait",
            std::time::Duration::from_secs(5),
            move || cancelled.load(Ordering::SeqCst),
        )
        .unwrap();
        assert!(output.contains("command interrupted"));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
