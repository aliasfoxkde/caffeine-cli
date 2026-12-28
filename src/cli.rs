use serde_json::{Map, Value};

#[derive(Debug, Default, PartialEq)]
pub struct Launch {
    pub session: Option<String>,
    pub isolated: bool,
    pub config: Option<Map<String, Value>>,
    pub command: Vec<String>,
}

pub fn targets_local_session(explicit: Option<&str>, inherited: Option<&str>) -> bool {
    explicit.or(inherited).unwrap_or_default().is_empty()
}

pub fn normalize_aliases(launch: &mut Launch) {
    match launch.command.first().map(String::as_str) {
        Some("?") => launch.command[0] = "help".to_owned(),
        Some("new") => {
            launch
                .command
                .splice(0..1, ["chat".to_owned(), "new".to_owned()]);
        }
        Some("thinking" | "effort") => launch.command[0] = "reasoning".to_owned(),
        Some("resume") => {
            launch
                .command
                .splice(0..1, ["chat".to_owned(), "resume".to_owned()]);
        }
        _ => {}
    };
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Launch, String> {
    let mut launch = Launch::default();
    let mut command_started = false;

    for arg in args {
        if let Some(session) = arg.strip_prefix("--session=") {
            launch.session = Some(session.to_owned());
        } else if !command_started && arg == "--isolated" {
            launch.isolated = true;
        } else if !command_started && arg.starts_with("--config=") {
            let raw = arg.split_once('=').map_or("", |(_, value)| value);
            let value: Value =
                serde_json::from_str(raw).map_err(|error| format!("--config: {error}"))?;
            let Some(values) = value.as_object() else {
                return Err("Expected a JSON object in --config".to_owned());
            };
            merge(launch.config.get_or_insert_with(Map::new), values);
        } else if !command_started && (arg == "--config" || arg.starts_with("--isolated=")) {
            return Err("Use --isolated or --config='{...}'".to_owned());
        } else {
            command_started = true;
            launch.command.push(arg);
        }
    }

    if (launch.isolated || launch.config.is_some())
        && launch
            .session
            .as_deref()
            .is_some_and(|session| !session.is_empty())
    {
        return Err("Launch options cannot change a running session".to_owned());
    }
    Ok(launch)
}

fn merge(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    for (key, value) in source {
        let merged = match (target.get_mut(key), value.as_object()) {
            (Some(Value::Object(existing)), Some(incoming)) => {
                merge(existing, incoming);
                true
            }
            _ => false,
        };
        if !merged {
            target.insert(key.clone(), value.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn launch_options_precede_command_and_merge_nested_objects() {
        let parsed = parse_args(args(&[
            "--config={\"params\":{\"temperature\":0.2},\"model\":\"a\"}",
            "--config={\"params\":{\"top_p\":0.8}}",
            "model",
            "--isolated",
        ]))
        .unwrap();

        let config = parsed.config.unwrap();
        assert_eq!(config["model"], "a");
        assert_eq!(config["params"], json!({"temperature": 0.2, "top_p": 0.8}));
        assert_eq!(parsed.command, ["model", "--isolated"]);
        assert!(!parsed.isolated);
    }

    #[test]
    fn launch_options_are_rejected_when_forwarding_to_a_session() {
        let error = parse_args(args(&["--session=abc", "--isolated", "model"])).unwrap_err();
        assert_eq!(error, "Launch options cannot change a running session");
        let error = parse_args(args(&["--session=abc", "--config={}", "model"])).unwrap_err();
        assert_eq!(error, "Launch options cannot change a running session");
        assert!(parse_args(args(&["--session=", "--config={}", "model"])).is_ok());
    }

    #[test]
    fn malformed_launch_options_match_the_python_cli_contract() {
        assert_eq!(
            parse_args(args(&["--config"])).unwrap_err(),
            "Use --isolated or --config='{...}'"
        );
        assert_eq!(
            parse_args(args(&["--config=[]"])).unwrap_err(),
            "Expected a JSON object in --config"
        );
    }

    #[test]
    fn explicit_empty_session_clears_inherited_target() {
        assert!(targets_local_session(Some(""), Some("running-session")));
        assert!(!targets_local_session(None, Some("running-session")));
        assert!(targets_local_session(None, None));
    }

    #[test]
    fn command_aliases_normalize_before_dispatch() {
        let mut launch = parse_args(args(&["?", "--json"])).unwrap();
        normalize_aliases(&mut launch);
        assert_eq!(launch.command, ["help", "--json"]);

        let mut launch = parse_args(args(&["new", "--jsonl"])).unwrap();
        normalize_aliases(&mut launch);
        assert_eq!(launch.command, ["chat", "new", "--jsonl"]);

        for alias in ["thinking", "effort"] {
            let mut launch = parse_args(args(&[alias, "high"])).unwrap();
            normalize_aliases(&mut launch);
            assert_eq!(launch.command, ["reasoning", "high"]);
        }

        let mut launch = parse_args(args(&["resume", "abc"])).unwrap();
        normalize_aliases(&mut launch);
        assert_eq!(launch.command, ["chat", "resume", "abc"]);
    }
}
