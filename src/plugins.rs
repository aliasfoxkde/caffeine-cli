use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_MANIFEST_BYTES: usize = 1_048_576;
const MAX_RULES: usize = 256;
const MAX_CAPABILITIES: usize = 64;
const CAPABILITIES: &[&str] = &[
    "chat.read",
    "chat.write",
    "config.read",
    "config.write",
    "network",
    "project.read",
    "project.write",
    "terminal",
    "ui.dialog",
];

#[derive(Debug, Clone, PartialEq)]
pub struct PluginManifest {
    pub schema_version: u64,
    pub name: String,
    pub version: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub compatibility: Option<String>,
    pub disabled: bool,
    pub capabilities: Vec<String>,
    pub config_schema: Option<Value>,
    pub formatting: Vec<Value>,
    pub commands: Vec<Value>,
    pub extras: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginRecord {
    pub path: PathBuf,
    pub manifest: PluginManifest,
    pub enabled: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Discovery {
    pub plugins: Vec<PluginRecord>,
    pub issues: Vec<String>,
}

pub fn discover(roots: &[PathBuf], switches: Option<&Map<String, Value>>) -> Discovery {
    let mut result = Discovery::default();
    let mut seen = HashSet::new();

    for root in roots {
        let folder = root.join("plugins");
        if !is_directory(&folder) {
            continue;
        }
        for author in entries(&folder, &mut result.issues) {
            if !is_directory(&author) {
                continue;
            }
            for repo in entries(&author, &mut result.issues) {
                if !is_directory(&repo) {
                    continue;
                }
                let Some(name) = plugin_name(&author, &repo) else {
                    result
                        .issues
                        .push(format!("invalid plugin path: {}", repo.display()));
                    continue;
                };
                if !seen.insert(name.clone()) {
                    continue;
                }
                let manifest_path = repo.join("plugin.json");
                if !is_regular_file(&manifest_path) {
                    result.issues.push(format!(
                        "plugin manifest is missing or unsafe: {}",
                        manifest_path.display()
                    ));
                    continue;
                }
                let input = match read_manifest(&manifest_path) {
                    Ok(input) => input,
                    Err(error) => {
                        result.issues.push(format!(
                            "cannot read plugin manifest {}: {error}",
                            manifest_path.display()
                        ));
                        continue;
                    }
                };
                let manifest = match PluginManifest::parse(&input) {
                    Ok(manifest) if manifest.name == name => manifest,
                    Ok(manifest) => {
                        result.issues.push(format!(
                            "plugin path {name} disagrees with manifest name {}",
                            manifest.name
                        ));
                        continue;
                    }
                    Err(error) => {
                        result.issues.push(format!(
                            "invalid plugin manifest {}: {error}",
                            manifest_path.display()
                        ));
                        continue;
                    }
                };
                let enabled = match switches.and_then(|values| values.get(&name)) {
                    Some(Value::Bool(enabled)) => *enabled,
                    Some(_) => {
                        result
                            .issues
                            .push(format!("plugin switch {name} must be a boolean"));
                        false
                    }
                    None => !manifest.disabled,
                };
                result.plugins.push(PluginRecord {
                    path: repo,
                    manifest,
                    enabled,
                });
            }
        }
    }

    result
}

fn entries(folder: &Path, issues: &mut Vec<String>) -> Vec<PathBuf> {
    let mut paths = match fs::read_dir(folder) {
        Ok(entries) => entries
            .filter_map(|entry| match entry {
                Ok(entry) => Some(entry.path()),
                Err(error) => {
                    issues.push(format!(
                        "cannot read plugin directory {}: {error}",
                        folder.display()
                    ));
                    None
                }
            })
            .collect::<Vec<_>>(),
        Err(error) => {
            issues.push(format!(
                "cannot read plugin directory {}: {error}",
                folder.display()
            ));
            return Vec::new();
        }
    };
    paths.sort();
    paths
}

fn is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

fn read_manifest(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    if file.metadata().map_err(|error| error.to_string())?.len() > MAX_MANIFEST_BYTES as u64 {
        return Err(format!(
            "plugin manifest exceeds {MAX_MANIFEST_BYTES} bytes"
        ));
    }
    let mut input = String::new();
    file.take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_string(&mut input)
        .map_err(|error| error.to_string())?;
    if input.len() > MAX_MANIFEST_BYTES {
        return Err(format!(
            "plugin manifest exceeds {MAX_MANIFEST_BYTES} bytes"
        ));
    }
    Ok(input)
}

fn plugin_name(author: &Path, repo: &Path) -> Option<String> {
    let name = format!(
        "{}/{}",
        author.file_name()?.to_str()?,
        repo.file_name()?.to_str()?
    );
    validate_name(&name).ok().map(|()| name)
}

impl PluginManifest {
    pub fn parse(input: &str) -> Result<Self, String> {
        if input.len() > MAX_MANIFEST_BYTES {
            return Err(format!(
                "plugin manifest exceeds {MAX_MANIFEST_BYTES} bytes"
            ));
        }

        let value: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let Value::Object(mut fields) = value else {
            return Err("plugin manifest must be a JSON object".to_owned());
        };
        let schema_version = take_u64(&mut fields, "schema_version")?.unwrap_or(0);
        if schema_version > 1 {
            return Err(format!(
                "unsupported plugin manifest version {schema_version}"
            ));
        }

        let name = take_string(&mut fields, "name")?
            .ok_or_else(|| "plugin manifest is missing name".to_owned())?;
        validate_name(&name)?;
        let version = take_string(&mut fields, "version")?;
        if schema_version == 1 && version.is_none() {
            return Err("version 1 plugin manifest is missing version".to_owned());
        }
        if let Some(version) = &version {
            validate_version(version)?;
        }

        let title = take_string(&mut fields, "title")?;
        let description = take_string(&mut fields, "description")?;
        let compatibility = take_string(&mut fields, "a0lite")?;
        let disabled = take_bool(&mut fields, "disabled")?.unwrap_or(false);
        let capabilities = take_strings(&mut fields, "capabilities")?.unwrap_or_default();
        if capabilities.len() > MAX_CAPABILITIES {
            return Err(format!(
                "plugin manifest capabilities exceed {MAX_CAPABILITIES} entries"
            ));
        }
        if schema_version == 1 {
            for capability in &capabilities {
                if !CAPABILITIES.contains(&capability.as_str()) {
                    return Err(format!("unknown plugin capability: {capability}"));
                }
            }
        }

        let config_schema = take_optional_object(&mut fields, "config_schema")?.map(Value::Object);
        let formatting = take_rules(&mut fields, "formatting")?;
        let commands = take_rules(&mut fields, "commands")?;
        let mut extras = take_optional_object(&mut fields, "_extras")?.unwrap_or_default();
        extras.extend(fields);

        Ok(Self {
            schema_version,
            name,
            version,
            title,
            description,
            compatibility,
            disabled,
            capabilities,
            config_schema,
            formatting,
            commands,
            extras,
        })
    }
}

fn take_string(fields: &mut Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match fields.remove(key) {
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(format!("plugin manifest field {key} must be a string")),
        None => Ok(None),
    }
}

fn take_u64(fields: &mut Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match fields.remove(key) {
        Some(Value::Number(value)) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("plugin manifest field {key} must be a non-negative integer")),
        Some(_) => Err(format!("plugin manifest field {key} must be an integer")),
        None => Ok(None),
    }
}

fn take_bool(fields: &mut Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match fields.remove(key) {
        Some(Value::Bool(value)) => Ok(Some(value)),
        Some(_) => Err(format!("plugin manifest field {key} must be a boolean")),
        None => Ok(None),
    }
}

fn take_strings(fields: &mut Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(value) = fields.remove(key) else {
        return Ok(None);
    };
    let Value::Array(values) = value else {
        return Err(format!(
            "plugin manifest field {key} must be an array of strings"
        ));
    };
    values
        .into_iter()
        .map(|value| match value {
            Value::String(value) => Ok(value),
            _ => Err(format!(
                "plugin manifest field {key} must be an array of strings"
            )),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn take_optional_object(
    fields: &mut Map<String, Value>,
    key: &str,
) -> Result<Option<Map<String, Value>>, String> {
    match fields.remove(key) {
        Some(Value::Object(value)) => Ok(Some(value)),
        Some(_) => Err(format!("plugin manifest field {key} must be an object")),
        None => Ok(None),
    }
}

fn take_rules(fields: &mut Map<String, Value>, key: &str) -> Result<Vec<Value>, String> {
    let Some(value) = fields.remove(key) else {
        return Ok(Vec::new());
    };
    let Value::Array(values) = value else {
        return Err(format!("plugin manifest field {key} must be an array"));
    };
    if values.len() > MAX_RULES {
        return Err(format!(
            "plugin manifest field {key} exceeds {MAX_RULES} entries"
        ));
    }
    Ok(values)
}

fn validate_name(name: &str) -> Result<(), String> {
    let valid_part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    };
    let mut parts = name.split('/');
    if parts.next().is_some_and(valid_part)
        && parts.next().is_some_and(valid_part)
        && parts.next().is_none()
    {
        Ok(())
    } else {
        Err("plugin name must be lowercase author/repo".to_owned())
    }
}

fn validate_version(version: &str) -> Result<(), String> {
    if !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    {
        Ok(())
    } else {
        Err("plugin version must contain only ASCII letters, digits, '.', '-' or '+'".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> std::io::Result<Self> {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "a0lite-plugin-test-{}-{stamp}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_plugin(root: &Path, name: &str, manifest: &str) -> std::io::Result<PathBuf> {
        let path = root.join("plugins").join(name);
        fs::create_dir_all(&path)?;
        fs::write(path.join("plugin.json"), manifest)?;
        Ok(path)
    }

    #[test]
    fn reads_existing_python_plugin_manifests_and_preserves_unknown_fields() {
        let manifest = PluginManifest::parse(
            r#"{"name":"a0lite/pipe","title":"Pipe","version":"0.1.0","a0lite":">=0.11.3","legacy_option":{"enabled":true}}"#,
        )
        .expect("legacy manifest should parse");

        assert_eq!(manifest.schema_version, 0);
        assert_eq!(manifest.compatibility.as_deref(), Some(">=0.11.3"));
        assert_eq!(manifest.extras["legacy_option"], json!({"enabled": true}));
    }

    #[test]
    fn bundled_python_plugin_manifests_remain_readable() {
        let manifests = [
            include_str!("../a0lite/plugins/a0lite/acp/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/anthropic/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/codex/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/gemini/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/goal/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/heal/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/image/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/pipe/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/tips/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/transcript/plugin.json"),
            include_str!("../a0lite/plugins/a0lite/update/plugin.json"),
        ];

        for input in manifests {
            PluginManifest::parse(input).expect("bundled plugin manifest should parse");
        }
    }

    #[test]
    fn rejects_unknown_capabilities_in_versioned_manifests() {
        let error = PluginManifest::parse(
            r#"{"schema_version":1,"name":"team/plugin","version":"1.0.0","capabilities":["terminal.root"]}"#,
        )
        .expect_err("unrecognized capabilities must fail closed");

        assert_eq!(error, "unknown plugin capability: terminal.root");
    }

    #[test]
    fn limits_rule_counts_and_manifest_size() {
        let rules = vec![json!({}); MAX_RULES + 1];
        let input = json!({"schema_version": 1, "name": "team/plugin", "version": "1.0.0", "formatting": rules});
        assert_eq!(
            PluginManifest::parse(&input.to_string()).unwrap_err(),
            format!("plugin manifest field formatting exceeds {MAX_RULES} entries")
        );
        let capabilities = vec![json!("chat.read"); MAX_CAPABILITIES + 1];
        let input = json!({"schema_version": 1, "name": "team/plugin", "version": "1.0.0", "capabilities": capabilities});
        assert_eq!(
            PluginManifest::parse(&input.to_string()).unwrap_err(),
            format!("plugin manifest capabilities exceed {MAX_CAPABILITIES} entries")
        );
        assert!(PluginManifest::parse(&" ".repeat(MAX_MANIFEST_BYTES + 1)).is_err());
    }

    #[test]
    fn discovery_uses_nearest_root_and_separate_enablement_switches() -> std::io::Result<()> {
        let temp = TempDirectory::new()?;
        let closest = temp.0.join("closest");
        let further = temp.0.join("further");
        let closest_plugin = write_plugin(
            &closest,
            "team/tool",
            r#"{"name":"team/tool","version":"2.0.0","disabled":true}"#,
        )?;
        write_plugin(
            &further,
            "team/tool",
            r#"{"name":"team/tool","version":"1.0.0"}"#,
        )?;
        let mut switches = Map::new();
        switches.insert("team/tool".to_owned(), Value::Bool(true));
        let found = discover(&[closest, further], Some(&switches));

        assert!(found.issues.is_empty());
        assert_eq!(found.plugins.len(), 1);
        assert_eq!(found.plugins[0].path, closest_plugin);
        assert_eq!(found.plugins[0].manifest.version.as_deref(), Some("2.0.0"));
        assert!(found.plugins[0].enabled);
        Ok(())
    }

    #[test]
    fn discovery_rejects_oversized_manifests_without_loading_them() -> std::io::Result<()> {
        let temp = TempDirectory::new()?;
        let root = temp.0.join("root");
        let oversized = format!(
            "{{\"name\":\"team/tool\",\"version\":\"1.0.0\",\"padding\":\"{}\"}}",
            "x".repeat(MAX_MANIFEST_BYTES)
        );
        write_plugin(&root, "team/tool", &oversized)?;

        let found = discover(&[root], None);
        assert!(found.plugins.is_empty());
        assert_eq!(found.issues.len(), 1);
        assert!(found.issues[0].contains("plugin manifest exceeds"));
        Ok(())
    }
}
