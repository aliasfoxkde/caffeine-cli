use crate::plugins::PluginManifest;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const FILE_LIMIT: u64 = 512 * 1024;
const FILE_COUNT_LIMIT: usize = 128;
const TEXT_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct ConversionReport {
    pub path: PathBuf,
    pub manifest: Option<PluginManifest>,
    pub python_files: usize,
    pub hooks: BTreeSet<String>,
    pub capabilities: BTreeSet<String>,
    pub supported_declarative: Vec<String>,
    pub unsupported: Vec<String>,
}

impl ConversionReport {
    pub fn json(&self) -> Value {
        json!({
            "path": self.path,
            "manifest": self.manifest.as_ref().map(|manifest| json!({
                "name": manifest.name,
                "version": manifest.version,
                "capabilities": manifest.capabilities,
                "commands": manifest.commands.len(),
                "formatting": manifest.formatting.len(),
                "disabled": manifest.disabled
            })),
            "python_files": self.python_files,
            "hooks": self.hooks,
            "capabilities": self.capabilities,
            "supported_declarative": self.supported_declarative,
            "unsupported": self.unsupported,
            "manual_review": !self.unsupported.is_empty() || self.python_files > 0
        })
    }

    pub fn render(&self) -> String {
        let mut lines = vec![format!(
            "Plugin conversion report for {}",
            self.path.display()
        )];
        match &self.manifest {
            Some(manifest) => lines.push(format!(
                "Manifest: {} {}{}",
                manifest.name,
                manifest.version.as_deref().unwrap_or(""),
                if manifest.disabled { " (disabled)" } else { "" }
            )),
            None => lines.push("Manifest: missing or invalid plugin.json".to_owned()),
        }
        lines.push(format!("Python files inspected: {}", self.python_files));
        lines.push(format!(
            "Hooks: {}",
            if self.hooks.is_empty() {
                "none".to_owned()
            } else {
                self.hooks.iter().cloned().collect::<Vec<_>>().join(", ")
            }
        ));
        lines.push(format!(
            "Capabilities: {}",
            if self.capabilities.is_empty() {
                "none".to_owned()
            } else {
                self.capabilities
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ));
        lines.push(format!(
            "Declarative equivalents: {}",
            if self.supported_declarative.is_empty() {
                "none".to_owned()
            } else {
                self.supported_declarative.join(", ")
            }
        ));
        if self.unsupported.is_empty() {
            lines.push("Unsupported behavior: none".to_owned());
        } else {
            lines.push("Unsupported behavior requiring manual review:".to_owned());
            lines.extend(self.unsupported.iter().map(|item| format!("  - {item}")));
        }
        lines.push(format!(
            "Manual review: {}",
            if self.unsupported.is_empty() && self.python_files == 0 {
                "not required"
            } else {
                "required"
            }
        ));
        lines.join("\n")
    }
}

pub fn inspect(path: &Path) -> Result<ConversionReport, String> {
    if !path.is_absolute() {
        return Err("plugin path must be absolute".to_owned());
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("plugin path must be a real directory".to_owned());
    }
    let manifest_path = path.join("plugin.json");
    let manifest = match fs::symlink_metadata(&manifest_path) {
        Ok(meta) if meta.file_type().is_file() && meta.len() <= FILE_LIMIT => {
            fs::read_to_string(&manifest_path)
                .ok()
                .and_then(|text| PluginManifest::parse(&text).ok())
        }
        _ => None,
    };
    let mut report = ConversionReport {
        path: path.to_path_buf(),
        manifest,
        python_files: 0,
        hooks: BTreeSet::new(),
        capabilities: BTreeSet::new(),
        supported_declarative: Vec::new(),
        unsupported: Vec::new(),
    };
    if let Some(manifest) = &report.manifest {
        if !manifest.commands.is_empty() {
            report
                .supported_declarative
                .push("manifest.commands".to_owned());
        }
        if !manifest.formatting.is_empty() {
            report
                .supported_declarative
                .push("manifest.formatting".to_owned());
        }
        if manifest.config_schema.is_some() {
            report
                .supported_declarative
                .push("manifest.config_schema".to_owned());
        }
        if !manifest.capabilities.is_empty() {
            report
                .supported_declarative
                .push("manifest.capabilities".to_owned());
            report
                .capabilities
                .extend(manifest.capabilities.iter().cloned());
        }
    } else {
        report
            .unsupported
            .push("missing or invalid declarative plugin.json".to_owned());
    }
    let mut files = Vec::new();
    collect_python(path, &mut files, 0)?;
    if files.len() > FILE_COUNT_LIMIT {
        report.unsupported.push(format!(
            "plugin has more than {FILE_COUNT_LIMIT} Python files; conversion scan stopped"
        ));
        files.truncate(FILE_COUNT_LIMIT);
    }
    let mut total_text = 0usize;
    for file in files {
        let metadata = match fs::symlink_metadata(&file) {
            Ok(metadata) if metadata.file_type().is_file() && metadata.len() <= FILE_LIMIT => {
                metadata
            }
            _ => {
                report.unsupported.push(format!(
                    "unsafe or oversized Python file: {}",
                    file.display()
                ));
                continue;
            }
        };
        if metadata.len() as usize > TEXT_LIMIT.saturating_sub(total_text) {
            report
                .unsupported
                .push("Python source scan exceeded the 1 MiB limit".to_owned());
            break;
        }
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(_) => {
                report
                    .unsupported
                    .push(format!("Python file is not UTF-8: {}", file.display()));
                continue;
            }
        };
        total_text += text.len();
        report.python_files += 1;
        scan_source(&text, &mut report);
    }
    if report.python_files > 0 {
        report.unsupported.push(
            "Python plugin code must be reviewed and replaced with declarative manifest rules or a separately approved isolated worker".to_owned(),
        );
    }
    if report.capabilities.iter().any(|capability| {
        matches!(
            capability.as_str(),
            "network" | "terminal" | "config.write" | "project.write"
        )
    }) {
        report.unsupported.push(
            "requested capabilities include side effects that native Caffeine does not grant automatically".to_owned(),
        );
    }
    for issue in report.hooks.iter() {
        if issue.starts_with("@before") || issue.starts_with("@after") || issue.starts_with("@wrap")
        {
            report
                .unsupported
                .push(format!("Python hook {issue} has no declarative equivalent"));
        }
    }
    Ok(report)
}

fn collect_python(folder: &Path, files: &mut Vec<PathBuf>, depth: usize) -> Result<(), String> {
    if depth > 6 || files.len() > FILE_COUNT_LIMIT {
        return Ok(());
    }
    let entries = fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        let metadata =
            fs::symlink_metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect_python(&path, files, depth + 1)?;
        } else if metadata.is_file() && path.extension().is_some_and(|extension| extension == "py")
        {
            files.push(path);
            if files.len() > FILE_COUNT_LIMIT {
                break;
            }
        }
    }
    Ok(())
}

fn scan_source(source: &str, report: &mut ConversionReport) {
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("@command(") {
            report.hooks.insert("@command".to_owned());
        } else if trimmed.starts_with("@before(") {
            report.hooks.insert("@before".to_owned());
        } else if trimmed.starts_with("@after(") {
            report.hooks.insert("@after".to_owned());
        } else if trimmed.starts_with("@wrap(") {
            report.hooks.insert("@wrap".to_owned());
        } else if trimmed.starts_with("@extensible") {
            report.hooks.insert("@extensible".to_owned());
        } else if trimmed.starts_with("@box.on(") {
            report.hooks.insert("@box.on".to_owned());
        }
        if trimmed.contains("import pty")
            || trimmed.contains("import subprocess")
            || trimmed.contains("os.system(")
            || trimmed.contains("asyncio.create_subprocess")
        {
            report.capabilities.insert("terminal".to_owned());
        }
        if trimmed.contains("config.save(") || trimmed.contains("config.forget(") {
            report.capabilities.insert("config.write".to_owned());
        } else if trimmed.contains("config.load(") {
            report.capabilities.insert("config.read".to_owned());
        }
        if trimmed.contains("chat.update(")
            || trimmed.contains("chat.record(")
            || trimmed.contains("chat.meta")
        {
            report.capabilities.insert("chat.write".to_owned());
        }
        if trimmed.contains("urllib") || trimmed.contains("requests.") || trimmed.contains("httpx")
        {
            report.capabilities.insert("network".to_owned());
        }
        if trimmed.contains("including_path") || trimmed.contains("shutil.rmtree") {
            report.capabilities.insert("project.write".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn reports_python_hooks_capabilities_and_manifest_equivalents()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!(
            "caffeine-convert-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("extensions"))?;
        std::fs::write(
            root.join("plugin.json"),
            r#"{"name":"team/tool","version":"1.0.0","capabilities":["chat.read","network"],"commands":[{"name":"x"}]}"#,
        )?;
        std::fs::write(
            root.join("extensions/tool.py"),
            "@command(\"x\", \"Do a thing\")\n@before(\"core.kernel.run\")\nimport pty\nconfig.save({})\n",
        )?;
        let report = inspect(&root)?;
        assert_eq!(report.python_files, 1);
        assert!(report.hooks.contains("@command"));
        assert!(report.hooks.contains("@before"));
        assert!(report.capabilities.contains("terminal"));
        assert!(report.capabilities.contains("network"));
        let json = report.json();
        assert_eq!(json["manual_review"], true);
        assert!(report.render().contains("Unsupported behavior"));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
