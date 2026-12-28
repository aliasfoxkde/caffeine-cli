use crate::config::Snapshot;
use crate::paths::Paths;
use crate::provider::{FailureKind, Provider, ProviderError};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const INPUT_LIMIT: usize = 1024 * 1024;
const PROMPT_FILE_LIMIT: usize = 128 * 1024;
const CONTEXT_FILE_LIMIT: usize = 64 * 1024;
const CONTEXT_FILES_LIMIT: usize = 64;
const SKILL_FILE_LIMIT: usize = 64 * 1024;
const SKILL_COUNT_LIMIT: usize = 256;
const SKILL_DESCRIPTION_LIMIT: usize = 500;
const TOOL_ROUND_LIMIT: usize = 12;
const TOOL_CALL_LIMIT: usize = 24;

#[derive(Debug, Clone, PartialEq)]
pub enum TurnEvent {
    TextDelta(String),
    ToolStart {
        id: String,
        name: String,
    },
    ToolResult {
        id: String,
        name: String,
        result: String,
    },
    Completed {
        provider: String,
        model: String,
        usage: Value,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnResult {
    pub provider: String,
    pub model: String,
    pub usage: Value,
}

pub struct TurnRequest<'a> {
    pub provider: &'a Provider,
    pub model: &'a str,
    pub snapshot: &'a Snapshot,
    pub system_prompt: String,
    pub input: &'a str,
    pub messages: &'a mut Vec<Value>,
    pub allow_tools: bool,
    pub cancel: &'a crate::cancel::Token,
}

pub fn run_turn<F>(request: TurnRequest<'_>, mut emit: F) -> Result<TurnResult, ProviderError>
where
    F: FnMut(TurnEvent),
{
    let TurnRequest {
        provider,
        model,
        snapshot,
        system_prompt,
        input,
        messages,
        allow_tools,
        cancel,
    } = request;
    if input.len() > INPUT_LIMIT {
        return Err(ProviderError {
            kind: FailureKind::Permanent,
            message: "input exceeded the 1 MiB limit".to_owned(),
        });
    }
    let mut selected_provider = provider.clone();
    if let Some(model_body) = snapshot
        .settings
        .get("providers")
        .and_then(|providers| providers.get(&provider.name))
        .and_then(|settings| settings.get("models"))
        .and_then(|models| models.get(model))
        .and_then(|settings| settings.get("body"))
        .and_then(Value::as_object)
    {
        crate::config::merge(&mut selected_provider.body, model_body);
        strip_unset(&mut selected_provider.body);
    }
    let mut working = messages.clone();
    if working.is_empty() {
        working.push(json!({"role":"system","content":system_prompt}));
    }
    if !input.is_empty() {
        working.push(json!({"role":"user","content":input}));
    }
    let tools = if allow_tools {
        terminal_schema()
    } else {
        Vec::new()
    };
    let outcome = (|| -> Result<TurnResult, ProviderError> {
        let mut usage = Value::Object(serde_json::Map::new());
        let mut tool_calls_run = 0;
        let mut completed = false;
        for round in 0..=TOOL_ROUND_LIMIT {
            if cancel.requested() {
                return Err(cancelled_error());
            }
            let reply = provider_reply(
                &selected_provider,
                model,
                &working,
                &tools,
                &snapshot.environment,
                &mut emit,
                cancel,
            )?;
            merge_usage(&mut usage, &reply.usage);
            working.push(reply.message.clone());
            let calls = reply.message.get("tool_calls").and_then(Value::as_array);
            let Some(calls) = calls.filter(|calls| !calls.is_empty()) else {
                completed = true;
                break;
            };
            if !allow_tools {
                append_tool_results(
                    &mut working,
                    calls,
                    0,
                    "Error: local tool execution was denied; restart this command with `--tools` to authorize local shell execution",
                );
                return Err(ProviderError {
                    kind: FailureKind::Permanent,
                    message: "provider requested tools; restart this command with `--tools` to authorize local shell execution".to_owned(),
                });
            }
            if round == TOOL_ROUND_LIMIT || tool_calls_run + calls.len() > TOOL_CALL_LIMIT {
                append_tool_results(
                    &mut working,
                    calls,
                    0,
                    "Error: tool execution limit reached for this turn",
                );
                return Err(ProviderError {
                    kind: FailureKind::Permanent,
                    message: "tool execution limit reached for this turn".to_owned(),
                });
            }
            for (index, call) in calls.iter().enumerate() {
                if cancel.requested() {
                    append_tool_results(
                        &mut working,
                        calls,
                        index,
                        "Error: turn was interrupted before this tool ran",
                    );
                    return Err(cancelled_error());
                }
                tool_calls_run += 1;
                let id = call_id(call, index);
                let function = call.get("function").and_then(Value::as_object);
                let name = function
                    .and_then(|value| value.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                emit(TurnEvent::ToolStart {
                    id: id.clone(),
                    name: name.clone(),
                });
                let result = invoke_tool(
                    &name,
                    function.and_then(|value| value.get("arguments")),
                    cancel,
                );
                emit(TurnEvent::ToolResult {
                    id: id.clone(),
                    name,
                    result: result.clone(),
                });
                working.push(json!({"role":"tool","tool_call_id":id,"content":result}));
                if cancel.requested() {
                    append_tool_results(
                        &mut working,
                        calls,
                        index + 1,
                        "Error: turn was interrupted before this tool ran",
                    );
                    return Err(cancelled_error());
                }
            }
        }
        if !completed {
            return Err(ProviderError {
                kind: FailureKind::Permanent,
                message: "agent turn limit reached".to_owned(),
            });
        }
        Ok(TurnResult {
            provider: provider.name.clone(),
            model: model.to_owned(),
            usage,
        })
    })();
    // Always commit one consistent history, including matching results for failed tool calls.
    *messages = working;
    match outcome {
        Ok(result) => {
            emit(TurnEvent::Completed {
                provider: result.provider.clone(),
                model: result.model.clone(),
                usage: result.usage.clone(),
            });
            Ok(result)
        }
        Err(error) => Err(error),
    }
}

fn cancelled_error() -> ProviderError {
    ProviderError {
        kind: FailureKind::Cancelled,
        message: "cancelled".to_owned(),
    }
}

fn call_id(call: &Value, index: usize) -> String {
    call.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("call_{}", index + 1))
}

fn append_tool_results(messages: &mut Vec<Value>, calls: &[Value], start: usize, content: &str) {
    for (index, call) in calls.iter().enumerate().skip(start) {
        messages.push(json!({
            "role":"tool",
            "tool_call_id":call_id(call, index),
            "content":content
        }));
    }
}

enum ProviderMessage {
    Text(String),
    Done(Result<crate::provider::ProviderReply, ProviderError>),
}

fn provider_reply<F>(
    provider: &Provider,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    environment: &std::collections::BTreeMap<String, String>,
    emit: &mut F,
    cancel: &crate::cancel::Token,
) -> Result<crate::provider::ProviderReply, ProviderError>
where
    F: FnMut(TurnEvent),
{
    provider.chat_completions_cancellable(
        model,
        messages,
        tools,
        environment,
        cancel.inner(),
        |text| emit(TurnEvent::TextDelta(text.to_owned())),
        || {},
    )
}

fn terminal_schema() -> Vec<Value> {
    vec![json!({"type":"function","function":{
        "name":"terminal",
        "description":"Run one non-interactive shell command in the current working directory. Each call starts a fresh shell with no stdin. The command limit is 64 KiB, output is capped at 64 KiB per stream, and the deadline is 120 seconds.",
        "parameters":{"type":"object","properties":{"command":{"type":"string","description":"Shell command or script"}},"required":["command"],"additionalProperties":false}
    }})]
}

fn invoke_tool(name: &str, arguments: Option<&Value>, cancel: &crate::cancel::Token) -> String {
    if name != "terminal" {
        return format!("Error: unknown tool {name:?}; available tool: terminal");
    }
    let args: Value = match arguments.and_then(Value::as_str).unwrap_or("{}").parse() {
        Ok(args) => args,
        Err(_) => return "Error: tool arguments must be a JSON object".to_owned(),
    };
    let Some(command) = args.get("command").and_then(Value::as_str) else {
        return "Error: terminal requires a string `command`".to_owned();
    };
    if command.len() > 64 * 1024 {
        return "Error: terminal command exceeded the 64 KiB limit".to_owned();
    }
    match crate::terminal::run(command, cancel) {
        Ok(result) => result,
        Err(error) => format!("Error: {error}"),
    }
}

fn merge_usage(total: &mut Value, next: &Value) {
    let (Some(total), Some(next)) = (total.as_object_mut(), next.as_object()) else {
        return;
    };
    for (key, value) in next {
        if let Some(number) = value.as_u64() {
            let sum = total
                .get(key)
                .and_then(Value::as_u64)
                .unwrap_or_default()
                .saturating_add(number);
            total.insert(key.clone(), json!(sum));
        } else {
            total.insert(key.clone(), value.clone());
        }
    }
}

#[cfg(test)]
mod tool_tests {
    use super::invoke_tool;
    use crate::cancel::Token;
    use serde_json::json;

    #[test]
    fn unknown_tools_and_invalid_terminal_arguments_are_rejected() {
        let cancel = Token::new();
        assert!(invoke_tool("arbitrary", None, &cancel).contains("unknown tool"));
        assert!(
            invoke_tool("terminal", Some(&json!("not json")), &cancel)
                .contains("must be a JSON object")
        );
        assert!(invoke_tool("terminal", Some(&json!("{}")), &cancel).contains("requires a string"));
    }

    #[test]
    fn oversized_terminal_command_is_rejected_before_process_start() {
        let cancel = Token::new();
        let command = "x".repeat(64 * 1024 + 1);
        let arguments = json!(serde_json::to_string(&json!({"command":command})).unwrap());
        assert!(invoke_tool("terminal", Some(&arguments), &cancel).contains("64 KiB limit"));
    }
}

fn strip_unset(object: &mut serde_json::Map<String, Value>) {
    object.retain(|_, value| {
        if let Some(child) = value.as_object_mut() {
            strip_unset(child);
            !child.is_empty()
        } else {
            !value.is_null()
        }
    });
}

pub fn system_prompt(snapshot: &Snapshot, cwd: &Path) -> Result<String, String> {
    let paths = Paths::from_environment(crate::paths::install_root())?;
    let trust = paths.trust_answers();
    let roots = paths.roots(cwd, &trust, false)?;
    let skill_roots = paths.roots(cwd, &trust, true)?;
    system_prompt_with_paths(snapshot, &paths, &roots, &skill_roots, cwd, &trust)
}

fn system_prompt_with_paths(
    _snapshot: &Snapshot,
    paths: &Paths,
    roots: &[PathBuf],
    skill_roots: &[PathBuf],
    cwd: &Path,
    trust: &serde_json::Map<String, Value>,
) -> Result<String, String> {
    let mut prompt = prompt_file(roots, "system", include_str!("../a0lite/prompts/system.md"))?;
    let cwd_text = prompt_file(roots, "cwd", include_str!("../a0lite/prompts/cwd.md"))?
        .replace("{cwd}", &cwd.to_string_lossy());
    prompt.push_str(&section("cwd", &cwd_text));

    let files = context_files(paths, cwd, trust)?;
    if !files.is_empty() {
        let contents = files
            .iter()
            .map(|(path, text)| {
                format!(
                    "<file path=\"{}\">\n{}\n</file>",
                    path.display(),
                    text.trim()
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let context = prompt_file(
            roots,
            "context",
            include_str!("../a0lite/prompts/context.md"),
        )?
        .replace("{files}", &contents);
        prompt.push_str(&section("context", &context));
    }

    let skills = discover_skills(skill_roots)?;
    if !skills.is_empty() {
        let listing = skills
            .iter()
            .map(|(path, title, description)| format!("{path} | {title} | {description}"))
            .collect::<Vec<_>>()
            .join("\n");
        let skills_text =
            prompt_file(roots, "skills", include_str!("../a0lite/prompts/skills.md"))?
                .replace("{skills}", &listing);
        prompt.push_str(&section("skills", &skills_text));
    }

    let date_text = prompt_file(roots, "date", include_str!("../a0lite/prompts/date.md"))?
        .replace("{date}", &utc_date());
    prompt.push_str(&section("date", &date_text));
    Ok(prompt)
}

fn prompt_file(roots: &[PathBuf], name: &str, fallback: &str) -> Result<String, String> {
    for root in roots {
        let file = root.join("prompts").join(format!("{name}.md"));
        if file.is_file() {
            return Ok(read_limited(&file, PROMPT_FILE_LIMIT)?.trim().to_owned());
        }
    }
    Ok(fallback.trim().to_owned())
}

fn context_files(
    paths: &Paths,
    cwd: &Path,
    trust: &serde_json::Map<String, Value>,
) -> Result<Vec<(PathBuf, String)>, String> {
    let trusted_projects = paths
        .projects(cwd)?
        .into_iter()
        .filter(|project| {
            trust
                .get(&project.to_string_lossy().into_owned())
                .and_then(Value::as_bool)
                == Some(true)
        })
        .collect::<Vec<_>>();
    let mut files = Vec::new();
    for folder in cwd.ancestors() {
        let mut roots = vec![paths.personal(folder)?];
        if trusted_projects.iter().any(|project| project == folder) {
            roots.push(folder.join(".a0lite"));
            roots.push(folder.to_path_buf());
        }
        for root in roots {
            let file = root.join("AGENTS.md");
            if file.is_file() && !files.iter().any(|(path, _)| path == &file) {
                if files.len() >= CONTEXT_FILES_LIMIT {
                    return Err("too many applicable AGENTS.md files".to_owned());
                }
                files.push((file.clone(), read_limited(&file, CONTEXT_FILE_LIMIT)?));
            }
        }
    }
    files.reverse();
    Ok(files)
}

fn discover_skills(roots: &[PathBuf]) -> Result<Vec<(String, String, String)>, String> {
    let mut found: Vec<(String, String, String)> = Vec::new();
    let mut indices = HashMap::new();
    for root in roots.iter().rev() {
        let folder = root.join("skills");
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", folder.display())),
        };
        let mut entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let file = entry.path().join("SKILL.md");
            if !file.is_file() {
                continue;
            }
            if !indices.contains_key(&name) && found.len() >= SKILL_COUNT_LIMIT {
                return Err("too many skills in trusted config roots".to_owned());
            }
            let metadata = frontmatter(&read_limited(&file, SKILL_FILE_LIMIT)?);
            let title = metadata
                .get("name")
                .filter(|value| !value.is_empty())
                .cloned()
                .unwrap_or_else(|| name.clone());
            let description = metadata
                .get("description")
                .map(|value| value.chars().take(SKILL_DESCRIPTION_LIMIT).collect())
                .unwrap_or_default();
            let item = (file.display().to_string(), title, description);
            if let Some(index) = indices.get(&name).copied() {
                found[index] = item;
            } else {
                indices.insert(name, found.len());
                found.push(item);
            }
        }
    }
    Ok(found)
}

fn frontmatter(text: &str) -> HashMap<String, String> {
    let Some((metadata, _)) = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("---"))
    else {
        return HashMap::new();
    };
    metadata
        .lines()
        .filter_map(|line| {
            if line.starts_with(' ') || line.starts_with('\t') {
                return None;
            }
            let (key, value) = line.split_once(':')?;
            Some((
                key.trim().to_owned(),
                value.trim().trim_matches(['"', '\'']).to_owned(),
            ))
        })
        .collect()
}

fn section(name: &str, text: &str) -> String {
    format!("\n\n<{name}>\n{text}\n</{name}>")
}

fn read_limited(file: &Path, limit: usize) -> Result<String, String> {
    let metadata = fs::metadata(file).map_err(|error| format!("{}: {error}", file.display()))?;
    if metadata.len() > limit as u64 {
        return Err(format!(
            "{} exceeded the {limit} byte limit",
            file.display()
        ));
    }
    fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))
}

fn utc_date() -> String {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400;
    civil_date(days as i64)
}

fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> std::io::Result<Self> {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "caffeine-agent-{}-{stamp}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            settings: Default::default(),
            environment: BTreeMap::new(),
        }
    }

    #[test]
    fn date_formatter_uses_iso_calendar_dates() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_000), "2024-10-04");
    }

    #[test]
    fn frontmatter_extracts_simple_name_and_description() {
        let metadata = frontmatter("---\nname: review\ndescription: Check the patch\n---\nbody");
        assert_eq!(metadata["name"], "review");
        assert_eq!(metadata["description"], "Check the patch");
    }

    #[test]
    fn prompt_includes_only_trusted_project_instructions() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = TempDir::new()?;
        let home = temp.0.join("home");
        let state = temp.0.join("state");
        let cwd = temp.0.join("work");
        let install = temp.0.join("install");
        fs::create_dir_all(&home)?;
        fs::create_dir_all(&state)?;
        fs::create_dir_all(&cwd)?;
        fs::create_dir_all(install.join("prompts"))?;
        fs::write(cwd.join("AGENTS.md"), "project instruction")?;
        let paths = Paths::new(home, state, install);
        let mut trust = serde_json::Map::new();
        let roots = paths.roots(&cwd, &trust, false)?;
        let skill_roots = paths.roots(&cwd, &trust, true)?;
        let mut prompt =
            system_prompt_with_paths(&snapshot(), &paths, &roots, &skill_roots, &cwd, &trust)?;
        assert!(!prompt.contains("project instruction"));

        trust.insert(cwd.to_string_lossy().into_owned(), Value::Bool(true));
        let roots = paths.roots(&cwd, &trust, false)?;
        let skill_roots = paths.roots(&cwd, &trust, true)?;
        prompt = system_prompt_with_paths(&snapshot(), &paths, &roots, &skill_roots, &cwd, &trust)?;
        assert!(prompt.contains("project instruction"));
        assert!(prompt.contains(&format!(
            "<cwd>\nWorking directory, your shell starts here: {}\n</cwd>",
            cwd.display()
        )));
        Ok(())
    }
}
