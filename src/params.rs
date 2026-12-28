use serde_json::{Map, Value};

const PARAMS_USAGE: &str = "A parameter is set as <path>=<value>, such as temperature=0.7";
const FULL_PATH_ERROR: &str = "A full path is providers/<name>/body/<parameter> or providers/<name>/models/<id>/body/<parameter>";
const DEFAULT_REASONING_FIELD: &str = "reasoning_effort";
const DEFAULT_REASONING_LEVEL: &str = "default";

#[derive(Debug, PartialEq)]
pub enum ParamsError {
    InvalidArguments(String),
    Runtime(String),
}

#[derive(Debug, PartialEq)]
pub struct Prepared {
    pub output: String,
    pub updates: Option<Map<String, Value>>,
}

pub fn prepare_params(
    settings: &Map<String, Value>,
    args: &[String],
) -> Result<Prepared, ParamsError> {
    let input = args.join(" ");
    let mut updates = Map::new();
    for pair in split_pairs(input.trim()) {
        let Some((path, raw)) = pair.split_once('=') else {
            return Err(ParamsError::InvalidArguments(PARAMS_USAGE.to_owned()));
        };
        if path.is_empty() || path.split('/').any(str::is_empty) {
            return Err(ParamsError::InvalidArguments(PARAMS_USAGE.to_owned()));
        }
        let value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
        };
        let keys = keys(settings, path)?;
        insert_update(&mut updates, &keys, value);
    }
    let mut updated = settings.clone();
    crate::config::merge(&mut updated, &updates);
    let body = effective_body(&updated)?;
    let output = serde_json::to_string_pretty(&Value::Object(body))
        .map_err(|error| ParamsError::Runtime(error.to_string()))?;
    Ok(Prepared {
        output,
        updates: if updates.is_empty() {
            None
        } else {
            Some(updates)
        },
    })
}

pub fn prepare_reasoning(
    settings: &Map<String, Value>,
    args: &[String],
) -> Result<Prepared, ParamsError> {
    let (provider, _model) = selected(settings)?;
    let field = settings
        .get("providers")
        .and_then(|providers| providers.get(&provider))
        .and_then(|provider| provider.get("reasoning"))
        .and_then(|reasoning| reasoning.get("field"))
        .and_then(Value::as_str)
        .filter(|field| !field.is_empty())
        .unwrap_or(DEFAULT_REASONING_FIELD);
    let body = effective_body(settings)?;
    let current = value_at_path(&body, field)
        .map(level_text)
        .unwrap_or_else(|| DEFAULT_REASONING_LEVEL.to_owned());
    let joined = args.join(" ");
    let chosen = joined.trim();
    if chosen.is_empty() {
        return Ok(Prepared {
            output: current,
            updates: None,
        });
    }
    if chosen.contains(char::is_whitespace) {
        return Err(ParamsError::InvalidArguments(
            "usage: caffeine reasoning [level]".to_owned(),
        ));
    }
    let value = if chosen == DEFAULT_REASONING_LEVEL {
        Value::Null
    } else {
        Value::String(chosen.to_owned())
    };
    let keys = keys(settings, field)?;
    let mut updates = Map::new();
    insert_update(&mut updates, &keys, value);
    Ok(Prepared {
        output: format!("Reasoning changed to {chosen}"),
        updates: Some(updates),
    })
}

fn selected(settings: &Map<String, Value>) -> Result<(String, String), ParamsError> {
    let settings = Value::Object(settings.clone());
    let (provider, model) = crate::provider::selected(&settings)
        .map_err(|error| ParamsError::Runtime(error.message))?;
    Ok((provider.name, model))
}

fn effective_body(settings: &Map<String, Value>) -> Result<Map<String, Value>, ParamsError> {
    let value = Value::Object(settings.clone());
    let (provider, model) =
        crate::provider::selected(&value).map_err(|error| ParamsError::Runtime(error.message))?;
    let mut body = provider.body.clone();
    if let Some(model_body) = settings
        .get("providers")
        .and_then(|providers| providers.get(&provider.name))
        .and_then(|provider| provider.get("models"))
        .and_then(|models| models.get(&model))
        .and_then(|model| model.get("body"))
        .and_then(Value::as_object)
    {
        crate::config::merge(&mut body, model_body);
    }
    strip_unset(&mut body);
    Ok(body)
}

fn strip_unset(object: &mut Map<String, Value>) {
    object.retain(|_, value| {
        if let Some(child) = value.as_object_mut() {
            strip_unset(child);
            !child.is_empty()
        } else {
            !value.is_null()
        }
    });
}

fn value_at_path<'a>(body: &'a Map<String, Value>, field: &str) -> Option<&'a Value> {
    let mut segments = field.split('/');
    let first = segments.next()?;
    let mut value = body.get(first)?;
    for segment in segments {
        value = value.as_object()?.get(segment)?;
    }
    Some(value)
}

fn level_text(value: &Value) -> String {
    match value {
        Value::Null => DEFAULT_REASONING_LEVEL.to_owned(),
        Value::String(text) if text.is_empty() => DEFAULT_REASONING_LEVEL.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn keys(settings: &Map<String, Value>, path: &str) -> Result<Vec<String>, ParamsError> {
    if let Some(full) = path.strip_prefix("providers/") {
        let Some((head, rest)) = full.split_once("/body/") else {
            return Err(ParamsError::InvalidArguments(FULL_PATH_ERROR.to_owned()));
        };
        if head.is_empty() || rest.is_empty() || rest.split('/').any(str::is_empty) {
            return Err(ParamsError::InvalidArguments(FULL_PATH_ERROR.to_owned()));
        }
        let (name, model) = match head.split_once("/models/") {
            Some((name, model)) if !name.is_empty() && !model.is_empty() => (name, Some(model)),
            Some(_) => return Err(ParamsError::InvalidArguments(FULL_PATH_ERROR.to_owned())),
            None => (head, None),
        };
        let mut keys = vec!["providers".to_owned(), name.to_owned()];
        if let Some(model) = model {
            keys.push("models".to_owned());
            keys.push(model.to_owned());
        }
        keys.push("body".to_owned());
        keys.extend(rest.split('/').map(str::to_owned));
        return Ok(keys);
    }
    let (provider, model) = selected(settings)?;
    let mut keys = vec![
        "providers".to_owned(),
        provider,
        "models".to_owned(),
        model,
        "body".to_owned(),
    ];
    keys.extend(path.split('/').map(str::to_owned));
    Ok(keys)
}

fn insert_update(updates: &mut Map<String, Value>, keys: &[String], value: Value) {
    let mut nested = value;
    for key in keys.iter().rev() {
        let mut wrapper = Map::new();
        wrapper.insert(key.clone(), nested);
        nested = Value::Object(wrapper);
    }
    if let Value::Object(map) = nested {
        crate::config::merge(updates, &map);
    }
}

fn split_pairs(input: &str) -> Vec<&str> {
    let bytes = input.as_bytes();
    let mut pairs = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            let mut next = index;
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            let mut end = next;
            while end < bytes.len() && !bytes[end].is_ascii_whitespace() && bytes[end] != b'=' {
                end += 1;
            }
            if end > next && end < bytes.len() && bytes[end] == b'=' && start < index {
                pairs.push(&input[start..index]);
                start = next;
            }
            index = next;
        } else {
            index += 1;
        }
    }
    if start < input.len() {
        pairs.push(&input[start..]);
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings() -> Map<String, Value> {
        json!({
            "provider": "fixture",
            "model": "test-model",
            "providers": {"fixture": {
                "url": "http://127.0.0.1:1/v1",
                "body": {"temperature": 0.1, "keep": true},
                "models": {"test-model": {"body": {"top_p": 0.9}}}
            }}
        })
        .as_object()
        .unwrap()
        .clone()
    }

    #[test]
    fn params_reads_effective_body_and_merges_nested_updates() {
        let initial = prepare_params(&settings(), &[]).unwrap();
        let body: Value = serde_json::from_str(&initial.output).unwrap();
        assert_eq!(body["temperature"], 0.1);
        assert_eq!(body["top_p"], 0.9);
        assert!(initial.updates.is_none());

        let updated = prepare_params(
            &settings(),
            &[
                "temperature=0.7".into(),
                "system=You are helpful".into(),
                "extra=1".into(),
            ],
        )
        .unwrap();
        let updates = updated.updates.unwrap();
        let body = &updates["providers"]["fixture"]["models"]["test-model"]["body"];
        assert_eq!(body["temperature"], 0.7);
        assert_eq!(body["system"], "You are helpful");
        assert_eq!(body["extra"], 1);
    }

    #[test]
    fn params_empty_value_removes_override_and_full_path_is_supported() {
        let removed = prepare_params(&settings(), &["temperature=".into()]).unwrap();
        let updates = removed.updates.unwrap();
        assert!(
            updates["providers"]["fixture"]["models"]["test-model"]["body"]["temperature"]
                .is_null()
        );
        assert!(!removed.output.contains("temperature"));

        let full =
            prepare_params(&settings(), &["providers/fixture/body/override=abc".into()]).unwrap();
        assert_eq!(
            full.updates.unwrap()["providers"]["fixture"]["body"]["override"],
            "abc"
        );
        assert!(matches!(
            prepare_params(&settings(), &["providers/fixture/body=1".into()]),
            Err(ParamsError::InvalidArguments(_))
        ));
    }

    #[test]
    fn reasoning_reads_current_level_and_sets_or_clears_it() {
        assert_eq!(
            prepare_reasoning(&settings(), &[]).unwrap().output,
            "default"
        );
        let set = prepare_reasoning(&settings(), &["high".into()]).unwrap();
        assert_eq!(set.output, "Reasoning changed to high");
        assert_eq!(
            set.updates.unwrap()["providers"]["fixture"]["models"]["test-model"]["body"]["reasoning_effort"],
            "high"
        );
        let cleared = prepare_reasoning(&settings(), &["default".into()]).unwrap();
        assert!(
            cleared.updates.unwrap()["providers"]["fixture"]["models"]["test-model"]["body"]
                ["reasoning_effort"]
                .is_null()
        );
    }
}
