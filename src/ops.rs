use crate::config::Snapshot;
use crate::paths::Paths;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const TIPS_FILE_LIMIT: u64 = 128 * 1024;

pub fn trust(paths: &Paths, cwd: &Path, off: bool) -> Result<String, String> {
    let projects = paths.projects(cwd)?;
    if projects.is_empty() {
        return Err("No AGENTS.md, .a0lite or .agents/skills here or in a folder above".to_owned());
    }
    let mut lines = Vec::new();
    for project in projects {
        paths.set_trust(&project, !off)?;
        lines.push(format!(
            "{}: {}",
            if off { "Not trusted" } else { "Trusted" },
            project.display()
        ));
    }
    Ok(lines.join("\n"))
}

pub fn info(paths: &Paths, cwd: &Path, snapshot: &Snapshot, json: bool) -> Result<String, String> {
    let roots = paths.roots(cwd, &paths.trust_answers(), false)?;
    let projects = paths.projects(cwd)?;
    let untrusted: Vec<String> = projects
        .iter()
        .filter(|project| {
            paths
                .trust_answers()
                .get(&project.to_string_lossy().into_owned())
                .and_then(Value::as_bool)
                != Some(true)
        })
        .map(|project| project.display().to_string())
        .collect();
    let provider = snapshot
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let model = snapshot
        .settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let model_label = [provider, model]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let switches = snapshot.settings.get("plugins").and_then(Value::as_object);
    let discovery = crate::plugins::discover(&roots, switches);
    let plugins: Vec<String> = discovery
        .plugins
        .iter()
        .map(|plugin| {
            format!(
                "{} {}{}",
                plugin.manifest.name,
                plugin.manifest.version.as_deref().unwrap_or(""),
                if plugin.enabled { "" } else { "  (off)" }
            )
            .trim_end()
            .to_owned()
        })
        .collect();
    if json {
        return serde_json::to_string_pretty(&json!({
            "version": env!("CARGO_PKG_VERSION"),
            "installation": paths.install_root,
            "cwd": cwd,
            "model": model_label,
            "configs": roots,
            "untrusted": untrusted,
            "plugins": plugins,
            "plugin_issues": discovery.issues
        }))
        .map_err(|error| error.to_string());
    }
    let mut blocks = vec![
        format!("Caffeine: {}", env!("CARGO_PKG_VERSION")),
        format!("Installation: {}", paths.install_root.display()),
        format!("Working directory: {}", cwd.display()),
        format!("Model: {model_label}"),
        format!(
            "Configs hierarchy, the last has the last word:\n{}",
            roots
                .iter()
                .map(|root| format!("  {}", root.display()))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    ];
    if !untrusted.is_empty() {
        blocks.push(format!("Not trusted:\n{}", untrusted.join("\n")));
    }
    blocks.push(format!(
        "Plugins:\n{}",
        plugins
            .iter()
            .map(|plugin| format!("  {plugin}"))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    if !discovery.issues.is_empty() {
        blocks.push(format!(
            "Plugin issues:\n{}",
            discovery
                .issues
                .iter()
                .map(|issue| format!("  {issue}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    Ok(blocks.join("\n"))
}

pub fn plugins(
    paths: &Paths,
    cwd: &Path,
    snapshot: &Snapshot,
    args: &[String],
) -> Result<String, String> {
    let action = args.first().map(String::as_str).unwrap_or("list");
    if action == "inspect" {
        let path = args
            .get(1)
            .filter(|_| args.len() <= 3)
            .ok_or_else(|| "usage: plugins inspect <absolute-path> [--json]".to_owned())?;
        let report = crate::convert::inspect(Path::new(path))?;
        if args.get(2).is_some_and(|value| value == "--json") {
            return serde_json::to_string_pretty(&report.json()).map_err(|error| error.to_string());
        }
        return Ok(report.render());
    }
    let roots = paths.roots(cwd, &paths.trust_answers(), false)?;
    let switches = snapshot.settings.get("plugins").and_then(Value::as_object);
    let discovery = crate::plugins::discover(&roots, switches);
    match action {
        "on" | "off" => {
            let name = args
                .get(1)
                .filter(|_| args.len() == 2)
                .ok_or_else(|| format!("Which plugin? plugins {action} <author/repo>"))?;
            if !discovery
                .plugins
                .iter()
                .any(|plugin| plugin.manifest.name == *name)
            {
                return Err(format!("No plugin {name}"));
            }
            let root = crate::config::personal_write_root(paths, cwd, &paths.trust_answers())?;
            let mut updates = Map::new();
            let mut switches = Map::new();
            switches.insert(name.clone(), Value::Bool(action == "on"));
            updates.insert("plugins".to_owned(), Value::Object(switches));
            crate::config::set_values(&root, &updates)?;
            Ok(format!("{name} is {action}"))
        }
        "list" | "--json" if args.len() <= 1 => {
            if action == "--json" {
                let rows: Vec<Value> = discovery
                    .plugins
                    .iter()
                    .map(|plugin| {
                        json!({
                            "name": plugin.manifest.name,
                            "version": plugin.manifest.version,
                            "title": plugin.manifest.title,
                            "description": plugin.manifest.description,
                            "enabled": plugin.enabled,
                            "capabilities": plugin.manifest.capabilities,
                            "execution": "disabled"
                        })
                    })
                    .collect();
                return serde_json::to_string_pretty(&json!({
                    "plugins": rows,
                    "issues": discovery.issues
                }))
                .map_err(|error| error.to_string());
            }
            if discovery.plugins.is_empty() {
                return Ok("No plugins".to_owned());
            }
            let mut lines: Vec<String> = discovery
                .plugins
                .iter()
                .map(|plugin| {
                    let state = if plugin.enabled { "on " } else { "off" };
                    let about = [plugin.manifest.title.as_deref(), plugin.manifest.description.as_deref()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    format!(
                        "{:<24} {state}  {:<8}{about}",
                        plugin.manifest.name,
                        plugin.manifest.version.as_deref().unwrap_or("")
                    )
                    .trim_end()
                    .to_owned()
                })
                .collect();
            lines.extend(discovery.issues.iter().map(|issue| format!("Warning: {issue}")));
            Ok(lines.join("\n"))
        }
        _ => Err("usage: plugins [list] [--json] | plugins on|off <author/repo> | plugins inspect <absolute-path> [--json]".to_owned()),
    }
}

pub fn init(paths: &Paths, cwd: &Path, args: &[String]) -> Result<String, String> {
    if args.len() > 1 || args.first().is_some_and(|value| value != "shared") {
        return Err("It is init, or init shared".to_owned());
    }
    let shared = args.first().is_some_and(|value| value == "shared");
    let root = if shared {
        cwd.join(".a0lite")
    } else {
        paths.personal(cwd)?
    };
    for child in ["extensions", "skills"] {
        fs::create_dir_all(root.join(child))
            .map_err(|error| format!("{}: {error}", root.join(child).display()))?;
    }
    if shared {
        paths.set_trust(cwd, true)?;
    }
    let roots = paths.roots(cwd, &paths.trust_answers(), false)?;
    Ok(format!(
        "Directory specific configuration initialized for {}.\nConfig files stored in {}\nCurrent configs hierarchy:\n{}",
        cwd.display(),
        root.display(),
        roots
            .iter()
            .map(|root| format!(" - {}", root.display()))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

pub fn cleanup(paths: &Paths, args: &[String]) -> Result<String, String> {
    if args.len() > 1 {
        return Err("It is cleanup, or cleanup <days>".to_owned());
    }
    let days = match args.first() {
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| "It is cleanup, or cleanup <days>".to_owned())?,
        None => 7,
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let cutoff = now.saturating_sub(days.saturating_mul(24 * 60 * 60));
    let chats = crate::chat_store::list_chats(&paths.state_home)?;
    let mut deleted = 0usize;
    for chat in chats {
        let last_used = chat.updated_at.unwrap_or(chat.created_at);
        if last_used < cutoff {
            crate::chat_store::clear_chat(&paths.state_home, &chat.id)?;
            deleted += 1;
        }
    }
    Ok(format!(
        "Deleted {deleted} old chats (older than {days} days)."
    ))
}

pub fn tips(paths: &Paths, cwd: &Path, snapshot: &Snapshot) -> Result<String, String> {
    let roots = paths.roots(cwd, &paths.trust_answers(), false)?;
    let switches = snapshot.settings.get("plugins").and_then(Value::as_object);
    let discovery = crate::plugins::discover(&roots, switches);
    let mut places: Vec<PathBuf> = roots;
    places.extend(
        discovery
            .plugins
            .into_iter()
            .filter(|plugin| plugin.enabled)
            .map(|plugin| plugin.path),
    );
    let mut seen = BTreeSet::new();
    let mut lines = Vec::new();
    for place in places {
        let path = place.join("tips.txt");
        if !path.is_file() {
            continue;
        }
        let metadata =
            fs::symlink_metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() || metadata.len() > TIPS_FILE_LIMIT {
            continue;
        }
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        for line in text.lines() {
            let normalized = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if !normalized.is_empty() && seen.insert(normalized.clone()) {
                lines.push(normalized);
            }
        }
    }
    Ok(if lines.is_empty() {
        "No tips".to_owned()
    } else {
        lines.join("\n")
    })
}

pub fn sessions(paths: &Paths) -> Result<String, String> {
    let mut active = Vec::new();
    for chat in crate::chat_store::list_chats(&paths.state_home)? {
        if let Err(error) = crate::chat_store::Chat::open(&paths.state_home, &chat.id)
            && error.contains("already open")
        {
            active.push(chat.id);
        }
    }
    Ok(if active.is_empty() {
        "No running sessions".to_owned()
    } else {
        active.join("\n")
    })
}
