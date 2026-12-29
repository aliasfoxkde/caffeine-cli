use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

static SIGNAL_EPOCH: AtomicUsize = AtomicUsize::new(0);
static CTRL_C_HANDLER: OnceLock<Result<(), String>> = OnceLock::new();

#[derive(Clone)]
pub struct CancellationToken {
    local: Arc<AtomicBool>,
    signal_epoch: Arc<AtomicUsize>,
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        Self {
            local: Arc::new(AtomicBool::new(false)),
            signal_epoch: Arc::new(AtomicUsize::new(SIGNAL_EPOCH.load(Ordering::Acquire))),
        }
    }

    pub fn install_ctrl_c(&self) -> Result<(), String> {
        match CTRL_C_HANDLER.get_or_init(install_handler) {
            Ok(()) => Ok(()),
            Err(error) => Err(error.clone()),
        }
    }

    pub fn cancel(&self) {
        self.local.store(true, Ordering::Release);
    }

    pub fn reset(&self) {
        self.local.store(false, Ordering::Release);
        self.signal_epoch
            .store(SIGNAL_EPOCH.load(Ordering::Acquire), Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.local.load(Ordering::Acquire)
            || self.signal_epoch.load(Ordering::Acquire) != SIGNAL_EPOCH.load(Ordering::Acquire)
    }

    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[cfg(unix)]
fn install_handler() -> Result<(), String> {
    unsafe extern "C" fn handle_interrupt(_: libc::c_int) {
        SIGNAL_EPOCH.fetch_add(1, Ordering::Release);
    }

    // POSIX signal handlers may only perform async-signal-safe operations.
    let previous_int = unsafe {
        libc::signal(
            libc::SIGINT,
            handle_interrupt as *const () as libc::sighandler_t,
        )
    };
    if previous_int == libc::SIG_ERR {
        return Err("could not install SIGINT handler".to_owned());
    }
    let previous_term = unsafe {
        libc::signal(
            libc::SIGTERM,
            handle_interrupt as *const () as libc::sighandler_t,
        )
    };
    if previous_term == libc::SIG_ERR {
        unsafe { libc::signal(libc::SIGINT, previous_int) };
        return Err("could not install SIGTERM handler".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn install_handler() -> Result<(), String> {
    unsafe extern "system" fn handle_interrupt(event: u32) -> windows_sys::core::BOOL {
        if event == windows_sys::Win32::System::Console::CTRL_C_EVENT
            || event == windows_sys::Win32::System::Console::CTRL_BREAK_EVENT
        {
            SIGNAL_EPOCH.fetch_add(1, Ordering::Release);
            1
        } else {
            0
        }
    }

    let installed = unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(handle_interrupt), 1)
    };
    if installed == 0 {
        Err("could not install interrupt handler".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
fn install_handler() -> Result<(), String> {
    Err("interrupt handling is unsupported on this target".to_owned())
}

#[cfg(test)]
mod tests {
    use super::CancellationToken;

    #[test]
    fn token_can_be_cancelled_and_reused_between_turns() {
        let token = CancellationToken::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
        assert!(!CancellationToken::new().is_cancelled());
        assert!(token.clone().is_cancelled());
        token.reset();
        assert!(!token.is_cancelled());
    }
}
