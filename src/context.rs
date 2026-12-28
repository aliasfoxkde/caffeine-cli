use crate::agent::TurnEvent;
use crate::cancel::Token;
use crate::config::Snapshot;
use crate::runtime::{Runtime, RuntimeError};
use serde_json::{Map, Value, json};
use std::path::Path;

pub const DEFAULT_COMPACT: u64 = 150_000;
pub const DEFAULT_LIMIT: u64 = 200_000;
const PROMPT_LIMIT: u64 = 128 * 1024;

pub fn limits(snapshot: &Snapshot) -> (u64, u64) {
    let context = snapshot.settings.get("context").and_then(Value::as_object);
    let compact = context
        .and_then(|values| values.get("compact"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_COMPACT);
    let limit = context
        .and_then(|values| values.get("limit"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LIMIT);
    (compact, limit)
}

pub fn estimate_messages(messages: &[Value]) -> u64 {
    let text = serde_json::to_string(messages).unwrap_or_default();
    (text.len() / 4) as u64
}

pub fn report(snapshot: &Snapshot, prompt: &str, messages: &[Value]) -> String {
    let (compact, limit) = limits(snapshot);
    let used = (prompt.len() as u64 / 4).saturating_add(estimate_messages(messages));
    format!(
        "{used} used · compacts at {compact} · limit {limit}\n\nEstimated context window breakdown:\n  System prompt: {} tokens\n  Conversation: {} tokens",
        prompt.len() / 4,
        estimate_messages(messages)
    )
}

pub fn report_json(snapshot: &Snapshot, prompt: &str, messages: &[Value]) -> Value {
    let (compact, limit) = limits(snapshot);
    let system = prompt.len() as u64 / 4;
    let conversation = estimate_messages(messages);
    json!({
        "used": system.saturating_add(conversation),
        "compact": compact,
        "limit": limit,
        "breakdown": {"system_prompt": system, "conversation": conversation}
    })
}

pub fn parse_count(text: &str) -> Option<u64> {
    let lower = text.trim().to_ascii_lowercase();
    if let Some(number) = lower.strip_suffix('k') {
        let value = number.parse::<f64>().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        Some((value * 1000.0).floor() as u64)
    } else {
        lower.parse::<u64>().ok()
    }
}

pub fn prepare_limits(
    snapshot: &Snapshot,
    args: &[String],
) -> Result<Option<Map<String, Value>>, String> {
    if args.is_empty() {
        return Ok(None);
    }
    if args.len() != 2 {
        return Err("Give two token counts, the smaller first: context 150k 200k".to_owned());
    }
    let compact = parse_count(&args[0])
        .ok_or_else(|| "Give two token counts, the smaller first: context 150k 200k".to_owned())?;
    let limit = parse_count(&args[1])
        .ok_or_else(|| "Give two token counts, the smaller first: context 150k 200k".to_owned())?;
    if compact == 0 || compact >= limit {
        return Err("Give two token counts, the smaller first: context 150k 200k".to_owned());
    }
    let _ = limits(snapshot);
    let mut context = Map::new();
    context.insert("compact".to_owned(), json!(compact));
    context.insert("limit".to_owned(), json!(limit));
    let mut updates = Map::new();
    updates.insert("context".to_owned(), Value::Object(context));
    Ok(Some(updates))
}

fn read_prompt(root: &Path, name: &str) -> Result<String, RuntimeError> {
    let path = root.join("prompts").join(name);
    let metadata = std::fs::metadata(&path).map_err(|error| {
        RuntimeError::new("prompt_error", format!("{}: {error}", path.display()))
    })?;
    if metadata.len() > PROMPT_LIMIT {
        return Err(RuntimeError::new(
            "prompt_error",
            format!("prompt file exceeds the 128 KiB limit: {}", path.display()),
        ));
    }
    std::fs::read_to_string(&path)
        .map_err(|error| RuntimeError::new("prompt_error", format!("{}: {error}", path.display())))
}

pub fn compact(
    runtime: &Runtime,
    messages: &mut Vec<Value>,
    instructions: &str,
    install_root: &Path,
) -> Result<String, RuntimeError> {
    if messages.is_empty() {
        return Ok("Nothing to compact".to_owned());
    }
    let mut request = read_prompt(install_root, "compaction.md")?;
    if !instructions.is_empty() {
        request.push_str("\n\n");
        request.push_str(instructions);
    }
    let wrapper = read_prompt(install_root, "compaction-summary.md")?;
    let mut working = messages.clone();
    let cancel = Token::new();
    let mut reply = String::new();
    runtime.turn(&mut working, &request, false, &cancel, |event| {
        if let TurnEvent::TextDelta(text) = event {
            reply.push_str(&text);
        }
    })?;
    let summary = wrapper.replace("{summary}", &reply);
    let mut replacement = Vec::new();
    if let Some(system) = messages
        .first()
        .filter(|message| message.get("role").and_then(Value::as_str) == Some("system"))
    {
        replacement.push(system.clone());
    }
    replacement.push(json!({"role":"user","content":summary}));
    *messages = replacement;
    Ok(format!(
        "Context compacted to {} tokens",
        estimate_messages(messages)
    ))
}
