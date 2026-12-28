use crate::cancellation::CancellationToken;
use std::sync::OnceLock;

#[derive(Clone, Default)]
pub struct Token(CancellationToken);

impl Token {
    pub fn new() -> Self {
        Self(CancellationToken::new())
    }

    pub fn request(&self) {
        self.0.cancel();
    }

    pub fn requested(&self) -> bool {
        self.0.is_cancelled()
    }

    pub fn inner(&self) -> &CancellationToken {
        &self.0
    }
}

static PROCESS_TOKEN: OnceLock<Token> = OnceLock::new();

fn process_token() -> &'static Token {
    PROCESS_TOKEN.get_or_init(Token::new)
}

pub fn requested() -> bool {
    process_token().requested()
}

pub fn request() {
    process_token().request();
}

pub fn reset() {
    process_token().0.reset();
}

pub fn install_signal_handlers() -> Result<(), String> {
    process_token().0.install_ctrl_c()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_wraps_the_shared_cancellation_contract() {
        let token = Token::new();
        assert!(!token.requested());
        token.request();
        assert!(token.inner().is_cancelled());
    }
}
