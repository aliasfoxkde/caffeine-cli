use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn merge(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    for (key, value) in source {
        match (target.get_mut(key), value.as_object()) {
            (Some(Value::Object(existing)), Some(incoming)) => merge(existing, incoming),
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

pub fn parse_env(text: &str, source: &str) -> Result<BTreeMap<String, String>, String> {
    if text.contains('\0') {
        return Err(format!("Invalid environment in {source}"));
    }
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.starts_with('#') {
            continue;
        }
        values.insert(name.to_owned(), parse_env_value(value));
    }
    Ok(values)
}

fn parse_env_value(value: &str) -> String {
    value.trim().trim_matches(['"', '\'']).to_owned()
}

pub fn read_env(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = root.join(".env");
    let Some(contents) = read_env_file(&path)? else {
        return Ok(BTreeMap::new());
    };
    parse_env(&contents, &path.display().to_string())
}

pub fn set_env_value(root: &Path, name: &str, value: &str) -> Result<(), String> {
    validate_env_name(name)?;
    if value.len() > 64 * 1024
        || value
            .chars()
            .any(|character| matches!(character, '\0' | '\n' | '\r'))
    {
        return Err("environment value must be one line and at most 64 KiB".to_owned());
    }
    let _lock = lock_config_root(root)?;
    let path = root.join(".env");
    let contents = read_env_file(&path)?.unwrap_or_default();
    let mut lines = contents
        .lines()
        .filter(|line| env_assignment_name(line) != Some(name))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    lines.push(format!("{name}={value}"));
    let output = format!("{}\n", lines.join("\n"));
    if output.len() > 1024 * 1024 {
        return Err("environment file exceeds the 1 MiB limit".to_owned());
    }
    crate::atomic_file::write(&path, output.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub fn forget_env_value(root: &Path, name: &str) -> Result<bool, String> {
    validate_env_name(name)?;
    let _lock = lock_config_root(root)?;
    let path = root.join(".env");
    let Some(contents) = read_env_file(&path)? else {
        return Ok(false);
    };
    let mut removed = false;
    let lines = contents
        .lines()
        .filter(|line| {
            let keep = env_assignment_name(line) != Some(name);
            removed |= !keep;
            keep
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if !removed {
        return Ok(false);
    }
    let output = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    crate::atomic_file::write(&path, output.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(true)
}

fn env_assignment_name(line: &str) -> Option<&str> {
    let line = line.trim();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let name = line.split_once('=')?.0.trim();
    (!name.is_empty() && !name.starts_with('#')).then_some(name)
}

fn validate_env_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let first = chars.next();
    if name.len() > 255
        || !first.is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        || !chars.all(|character| character == '_' || character.is_ascii_alphanumeric())
    {
        return Err("environment name must match [A-Za-z_][A-Za-z0-9_]*".to_owned());
    }
    Ok(())
}

fn read_env_file(path: &Path) -> Result<Option<String>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{} must be a regular file", path.display()));
    }
    if metadata.len() > 1024 * 1024 {
        return Err(format!("{} exceeds the 1 MiB limit", path.display()));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > 1024 * 1024 {
        return Err(format!("{} exceeds the 1 MiB limit", path.display()));
    }
    let contents =
        String::from_utf8(bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    if contents.contains('\0') {
        return Err(format!("Invalid environment in {}", path.display()));
    }
    Ok(Some(contents))
}

pub fn resolve(value: &str, environment: &BTreeMap<String, String>) -> String {
    value
        .strip_prefix('$')
        .map(|name| environment.get(name).cloned().unwrap_or_default())
        .unwrap_or_else(|| value.to_owned())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub settings: Map<String, Value>,
    pub environment: BTreeMap<String, String>,
}

pub fn load(roots_closest_first: &[impl AsRef<Path>]) -> Result<Snapshot, String> {
    let mut snapshot = Snapshot {
        settings: Map::new(),
        environment: BTreeMap::new(),
    };
    for root in roots_closest_first.iter().rev() {
        let root = root.as_ref();
        let config = root.join("config.json");
        if config.is_file() {
            let text = fs::read_to_string(&config)
                .map_err(|error| format!("{}: {error}", config.display()))?;
            let value: Value = serde_json::from_str(&text)
                .map_err(|error| format!("{}: {error}", config.display()))?;
            let Some(values) = value.as_object() else {
                return Err(format!("Expected a JSON object in {}", config.display()));
            };
            merge(&mut snapshot.settings, values);
        }
        let env = root.join(".env");
        if env.is_file() {
            let text =
                fs::read_to_string(&env).map_err(|error| format!("{}: {error}", env.display()))?;
            snapshot
                .environment
                .extend(parse_env(&text, &env.display().to_string())?);
        }
    }
    Ok(snapshot)
}

pub fn apply_launch_overrides(snapshot: &mut Snapshot, overrides: Option<&Map<String, Value>>) {
    if let Some(overrides) = overrides {
        merge(&mut snapshot.settings, overrides);
    }
}

pub fn set_value(root: &Path, pointer: &str, value: Value) -> Result<(), String> {
    let segments = pointer_segments(pointer)?;
    let _lock = lock_config_root(root)?;
    let mut document = Value::Object(read_config_file(&root.join("config.json"))?);
    set_nested(&mut document, &segments, value)?;
    let settings = document
        .as_object()
        .cloned()
        .ok_or_else(|| "config root must remain an object".to_owned())?;
    write_config_file(&root.join("config.json"), &settings)
}

pub fn set_values(root: &Path, values: &Map<String, Value>) -> Result<(), String> {
    let _lock = lock_config_root(root)?;
    let path = root.join("config.json");
    let mut settings = read_config_file(&path)?;
    merge(&mut settings, values);
    write_config_file(&path, &settings)
}

pub fn forget_value(root: &Path, pointer: &str) -> Result<bool, String> {
    let segments = pointer_segments(pointer)?;
    let _lock = lock_config_root(root)?;
    let mut document = Value::Object(read_config_file(&root.join("config.json"))?);
    if !remove_nested(&mut document, &segments)? {
        return Ok(false);
    }
    let settings = document.as_object().cloned().unwrap_or_default();
    write_config_file(&root.join("config.json"), &settings)?;
    Ok(true)
}

pub fn get_value<'a>(
    settings: &'a Map<String, Value>,
    pointer: &str,
) -> Result<Option<&'a Value>, String> {
    let segments = pointer_segments(pointer)?;
    let Some((first, rest)) = segments.split_first() else {
        return Ok(None);
    };
    let Some(value) = settings.get(first) else {
        return Ok(None);
    };
    Ok(if rest.is_empty() {
        Some(value)
    } else {
        get_nested(value, rest)
    })
}

fn get_nested<'a>(value: &'a Value, segments: &[String]) -> Option<&'a Value> {
    let (segment, rest) = segments.split_first()?;
    let child = match value {
        Value::Object(object) => object.get(segment)?,
        Value::Array(items) => items.get(parse_index(segment, items.len(), false).ok()?)?,
        _ => return None,
    };
    if rest.is_empty() {
        Some(child)
    } else {
        get_nested(child, rest)
    }
}

fn set_nested(value: &mut Value, segments: &[String], replacement: Value) -> Result<(), String> {
    let (segment, rest) = segments
        .split_first()
        .ok_or_else(|| "config path must identify a setting".to_owned())?;
    if rest.is_empty() {
        return match value {
            Value::Object(object) => {
                object.insert(segment.clone(), replacement);
                Ok(())
            }
            Value::Array(items) => {
                let index = parse_index(segment, items.len(), true)?;
                if index == items.len() {
                    items.push(replacement);
                } else {
                    items[index] = replacement;
                }
                Ok(())
            }
            _ => Err(format!(
                "config path component {segment:?} is not a container"
            )),
        };
    }
    match value {
        Value::Object(object) => {
            let child = object
                .entry(segment.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            set_nested(child, rest, replacement)
        }
        Value::Array(items) => {
            let index = parse_index(segment, items.len(), false)?;
            set_nested(&mut items[index], rest, replacement)
        }
        _ => Err(format!(
            "config path component {segment:?} is not a container"
        )),
    }
}

fn remove_nested(value: &mut Value, segments: &[String]) -> Result<bool, String> {
    let (segment, rest) = segments
        .split_first()
        .ok_or_else(|| "config path must identify a setting".to_owned())?;
    if rest.is_empty() {
        return match value {
            Value::Object(object) => Ok(object.remove(segment).is_some()),
            Value::Array(items) => {
                let Ok(index) = parse_index(segment, items.len(), false) else {
                    return Ok(false);
                };
                items.remove(index);
                Ok(true)
            }
            _ => Ok(false),
        };
    }
    let child = match value {
        Value::Object(object) => object.get_mut(segment),
        Value::Array(items) => match parse_index(segment, items.len(), false) {
            Ok(index) => items.get_mut(index),
            Err(_) => None,
        },
        _ => None,
    };
    match child {
        Some(child) => remove_nested(child, rest),
        None => Ok(false),
    }
}

fn parse_index(segment: &str, len: usize, allow_append: bool) -> Result<usize, String> {
    if allow_append && segment == "-" {
        return Ok(len);
    }
    if segment.is_empty()
        || (segment.len() > 1 && segment.starts_with('0'))
        || !segment.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(format!("invalid JSON Pointer array index {segment:?}"));
    }
    let index = segment
        .parse::<usize>()
        .map_err(|_| format!("invalid JSON Pointer array index {segment:?}"))?;
    if index > len || (!allow_append && index == len) {
        return Err(format!("JSON Pointer array index {index} is out of range"));
    }
    Ok(index)
}

pub fn personal_write_root(
    paths: &crate::paths::Paths,
    cwd: &Path,
    trust: &Map<String, Value>,
) -> Result<PathBuf, String> {
    let roots = paths.roots(cwd, trust, false)?;
    let first = roots
        .first()
        .ok_or_else(|| "no writable config root is available".to_owned())?;
    if first == &paths.install_root {
        return paths.personal(Path::new("/"));
    }
    if first.starts_with(paths.state_home.join("config")) {
        return Ok(first.clone());
    }
    paths.personal(first.parent().unwrap_or(Path::new("/")))
}

fn pointer_segments(pointer: &str) -> Result<Vec<String>, String> {
    if !pointer.starts_with('/') {
        return Err("config path must be a JSON Pointer beginning with '/'".to_owned());
    }
    let segments = pointer
        .split('/')
        .skip(1)
        .map(|part| {
            let mut decoded = String::new();
            let mut chars = part.chars();
            while let Some(character) = chars.next() {
                if character == '~' {
                    match chars.next() {
                        Some('0') => decoded.push('~'),
                        Some('1') => decoded.push('/'),
                        _ => {
                            return Err(
                                "config path contains an invalid JSON Pointer escape".to_owned()
                            );
                        }
                    }
                } else {
                    decoded.push(character);
                }
            }
            Ok(decoded)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if segments.is_empty() {
        return Err("config path must identify a setting".to_owned());
    }
    Ok(segments)
}

fn lock_config_root(root: &Path) -> Result<std::fs::File, String> {
    fs::create_dir_all(root).map_err(|error| format!("{}: {error}", root.display()))?;
    let metadata =
        fs::symlink_metadata(root).map_err(|error| format!("{}: {error}", root.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{} must be a real directory", root.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("{}: {error}", root.display()))?;
    }
    let path = root.join(".caffeine-config.lock");
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!("{} must be a regular file", path.display()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.lock()
        .map_err(|error| format!("could not lock config root {}: {error}", root.display()))?;
    Ok(file)
}

fn read_config_file(path: &Path) -> Result<Map<String, Value>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{} must be a regular file", path.display()));
    }
    if metadata.len() > 1024 * 1024 {
        return Err(format!("{} exceeds the 1 MiB limit", path.display()));
    }
    let file = fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    file.take((1024 * 1024 + 1) as u64)
        .read_to_end(&mut contents)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if contents.len() > 1024 * 1024 {
        return Err(format!("{} exceeds the 1 MiB limit", path.display()));
    }
    let value: Value = serde_json::from_slice(&contents)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| format!("Expected a JSON object in {}", path.display()))
}

fn write_config_file(path: &Path, settings: &Map<String, Value>) -> Result<(), String> {
    let mut contents = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    contents.push(b'\n');
    if contents.len() > 1024 * 1024 {
        return Err("config exceeds the 1 MiB limit".to_owned());
    }
    crate::atomic_file::write(path, &contents)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "caffeine-config-test-{}-{}-{sequence}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn nested_objects_merge_and_other_values_replace() {
        let mut base = json!({"model":"a", "params":{"temperature":0.2,"top_p":0.8}})
            .as_object()
            .unwrap()
            .clone();
        let update = json!({"model":"b", "params":{"temperature":0.4}});
        merge(&mut base, update.as_object().unwrap());
        assert_eq!(
            Value::Object(base),
            json!({"model":"b", "params":{"temperature":0.4,"top_p":0.8}})
        );
    }

    #[test]
    fn dotenv_values_and_resolution_follow_reference_rules() {
        let values = parse_env(
            "# ignored\nexport KEY=\"secret value\"\nEMPTY=\ninvalid\n",
            ".env",
        )
        .unwrap();
        assert_eq!(values["KEY"], "secret value");
        assert_eq!(values["EMPTY"], "");
        assert_eq!(resolve("$KEY", &values), "secret value");
        assert_eq!(resolve("literal", &values), "literal");
        assert_eq!(
            parse_env("QUOTED=\"a\"b\"\n", ".env").unwrap()["QUOTED"],
            "a\"b"
        );
        assert!(parse_env("BAD=\0VALUE", ".env").is_err());
    }

    #[test]
    fn personal_environment_writes_are_bounded_redacted_and_preserve_other_lines() {
        let temp = TempDir::new();
        let root = temp.0.join("personal");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(".env");
        fs::write(
            &path,
            "# keep this comment\nexport TOKEN=old\nOTHER=one\nTOKEN=duplicate\n",
        )
        .unwrap();

        set_env_value(&root, "TOKEN", "  secret value  ").unwrap();
        assert_eq!(read_env(&root).unwrap()["TOKEN"], "secret value");
        assert_eq!(read_env(&root).unwrap()["OTHER"], "one");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# keep this comment\nOTHER=one\n"));
        assert!(text.ends_with("TOKEN=  secret value  \n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        set_env_value(&root, "TOKEN", "\"quoted\"").unwrap();
        assert_eq!(read_env(&root).unwrap()["TOKEN"], "quoted");
        assert!(set_env_value(&root, "BAD-NAME", "value").is_err());
        assert!(set_env_value(&root, "TOKEN", "two\nlines").is_err());
        assert!(forget_env_value(&root, "TOKEN").unwrap());
        assert_eq!(
            read_env(&root).unwrap(),
            BTreeMap::from([("OTHER".to_owned(), "one".to_owned())])
        );
        #[cfg(unix)]
        {
            let outside = temp.0.join("outside.env");
            fs::write(&outside, "TOKEN=outside\n").unwrap();
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(outside, &path).unwrap();
            assert!(set_env_value(&root, "TOKEN", "new").is_err());
        }
    }

    #[test]
    fn launch_overrides_merge_into_the_process_snapshot_only() {
        let mut snapshot = Snapshot {
            settings: json!({"model":"local", "params":{"temperature":0.2}})
                .as_object()
                .unwrap()
                .clone(),
            environment: BTreeMap::from([("TOKEN".to_owned(), "secret".to_owned())]),
        };
        let overrides = json!({"params":{"top_p":0.8}});
        apply_launch_overrides(&mut snapshot, overrides.as_object());

        assert_eq!(
            Value::Object(snapshot.settings),
            json!({"model":"local", "params":{"temperature":0.2,"top_p":0.8}})
        );
        assert_eq!(snapshot.environment["TOKEN"], "secret");
    }

    #[test]
    fn persistent_settings_use_json_pointer_and_preserve_other_values() {
        let temp = TempDir::new();
        let root = temp.0.join("personal");
        set_value(&root, "/model", json!("test/model")).unwrap();
        set_value(&root, "/plugins/a~1b/enabled", json!(false)).unwrap();
        set_value(&root, "/routes", json!([{"model":"first"}])).unwrap();
        set_value(&root, "/routes/0/model", json!("fast")).unwrap();
        set_value(&root, "/routes/-", json!({"model":"safe"})).unwrap();
        let settings = read_config_file(&root.join("config.json")).unwrap();
        assert_eq!(settings["model"], "test/model");
        assert_eq!(settings["plugins"]["a/b"]["enabled"], false);
        assert_eq!(
            settings["routes"],
            json!([{"model":"fast"},{"model":"safe"}])
        );
        assert_eq!(
            get_value(&settings, "/routes/1/model").unwrap(),
            Some(&json!("safe"))
        );
        assert!(forget_value(&root, "/plugins/a~1b/enabled").unwrap());
        let settings = read_config_file(&root.join("config.json")).unwrap();
        assert_eq!(settings["model"], "test/model");
        assert!(settings["plugins"]["a/b"].get("enabled").is_none());
        assert!(!forget_value(&root, "/missing").unwrap());
    }

    #[test]
    fn related_settings_update_as_one_merged_config_write() {
        let temp = TempDir::new();
        let root = temp.0.join("personal");
        set_value(&root, "/provider", json!("old")).unwrap();
        set_value(&root, "/providers/old/key", json!("$OLD_KEY")).unwrap();
        let updates = json!({
            "provider":"new",
            "model":"",
            "providers":{"new":{"key":"$NEW_KEY"}}
        });

        set_values(&root, updates.as_object().unwrap()).unwrap();

        let saved = read_config_file(&root.join("config.json")).unwrap();
        assert_eq!(saved["provider"], "new");
        assert_eq!(saved["model"], "");
        assert_eq!(saved["providers"]["old"]["key"], "$OLD_KEY");
        assert_eq!(saved["providers"]["new"]["key"], "$NEW_KEY");
    }

    #[test]
    fn persistent_settings_reject_invalid_pointers_and_symlink_targets() {
        let temp = TempDir::new();
        assert!(set_value(&temp.0, "model", json!("x")).is_err());
        assert!(set_value(&temp.0, "/bad~2escape", json!("x")).is_err());
        #[cfg(unix)]
        {
            let root = temp.0.join("personal");
            fs::create_dir(&root).unwrap();
            let outside = temp.0.join("outside.json");
            fs::write(&outside, b"{}").unwrap();
            std::os::unix::fs::symlink(outside, root.join("config.json")).unwrap();
            assert!(set_value(&root, "/model", json!("x")).is_err());
        }
    }
}
