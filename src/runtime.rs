use crate::agent::{self, TurnEvent, TurnRequest, TurnResult};
use crate::cancel::Token;
use crate::config::Snapshot;
use crate::paths::Paths;
use crate::provider::{FailureKind, Provider, ProviderError};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
}

impl RuntimeError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: false,
        }
    }
}

impl From<ProviderError> for RuntimeError {
    fn from(error: ProviderError) -> Self {
        let (code, retryable) = match error.kind {
            FailureKind::Retryable => ("provider_retryable", true),
            FailureKind::Cancelled => ("cancelled", false),
            FailureKind::Permanent => ("provider_error", false),
        };
        Self {
            code,
            message: error.message,
            retryable,
        }
    }
}

pub struct Runtime {
    pub snapshot: Snapshot,
    pub provider: Provider,
    pub model: String,
    pub cwd: PathBuf,
    pub system_prompt: String,
}

impl Runtime {
    pub fn load(cwd: &Path, overrides: Option<&Map<String, Value>>) -> Result<Self, RuntimeError> {
        Self::from_snapshot(load_snapshot(cwd, overrides)?, cwd)
    }

    pub fn from_snapshot(mut snapshot: Snapshot, cwd: &Path) -> Result<Self, RuntimeError> {
        let system_prompt = agent::system_prompt(&snapshot, cwd)
            .map_err(|message| RuntimeError::new("prompt_error", message))?;
        let settings = Value::Object(snapshot.settings.clone());
        let (provider, model) =
            crate::provider::selected(&settings).map_err(|error| RuntimeError {
                code: "provider_config_error",
                retryable: false,
                message: error.message,
            })?;
        if let Some(variable) = provider
            .key
            .strip_prefix('$')
            .filter(|name| snapshot.environment.get(*name).is_none_or(String::is_empty))
        {
            return Err(RuntimeError::new(
                "missing_credential",
                format!("set the configured provider credential variable `{variable}`"),
            ));
        }
        snapshot.environment = merged_environment(snapshot.environment);
        Ok(Self {
            snapshot,
            provider,
            model,
            cwd: cwd.to_path_buf(),
            system_prompt,
        })
    }

    pub fn turn<F>(
        &self,
        messages: &mut Vec<Value>,
        input: &str,
        allow_tools: bool,
        cancel: &Token,
        emit: F,
    ) -> Result<TurnResult, RuntimeError>
    where
        F: FnMut(TurnEvent),
    {
        agent::run_turn(
            TurnRequest {
                provider: &self.provider,
                model: &self.model,
                snapshot: &self.snapshot,
                system_prompt: self.system_prompt.clone(),
                input,
                messages,
                allow_tools,
                cancel,
            },
            emit,
        )
        .map_err(RuntimeError::from)
    }

    pub fn models(&self) -> Result<Vec<String>, RuntimeError> {
        self.provider
            .models(&self.snapshot.environment)
            .map_err(RuntimeError::from)
    }
}

pub fn load_snapshot(
    cwd: &Path,
    overrides: Option<&Map<String, Value>>,
) -> Result<Snapshot, RuntimeError> {
    let paths = Paths::from_environment(crate::paths::install_root())
        .map_err(|error| RuntimeError::new("config_error", error))?;
    let roots = paths
        .roots(cwd, &paths.trust_answers(), false)
        .map_err(|error| RuntimeError::new("config_error", error))?;
    let mut snapshot =
        crate::config::load(&roots).map_err(|error| RuntimeError::new("config_error", error))?;
    snapshot.environment = merged_environment(snapshot.environment);
    if let Some(overrides) = overrides {
        crate::config::merge(&mut snapshot.settings, overrides);
    }
    Ok(snapshot)
}

fn merged_environment(mut base: BTreeMap<String, String>) -> BTreeMap<String, String> {
    base.extend(
        std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?))),
    );
    base
}
