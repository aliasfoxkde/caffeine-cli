use serde_json::{Map, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolve bundled resources at runtime. Never use the build-time source path.
///
/// Order: an explicit `CAFFEINE_INSTALL_ROOT`, `$EXE/a0lite`, a share layout,
/// then a bounded walk from the executable directory for repository development.
/// A missing resource tree falls back to `$EXE/a0lite` so embedded prompts still work.
pub fn install_root() -> PathBuf {
    if let Some(path) = env::var_os("CAFFEINE_INSTALL_ROOT") {
        let path = PathBuf::from(path);
        if path.join("config.json").is_file() {
            return path;
        }
    }
    let Ok(executable) = env::current_exe() else {
        return PathBuf::from("a0lite");
    };
    let Some(directory) = executable.parent() else {
        return PathBuf::from("a0lite");
    };
    let direct = directory.join("a0lite");
    if direct.join("config.json").is_file() {
        return direct;
    }
    if directory.join("config.json").is_file() {
        return directory.to_path_buf();
    }
    let share = directory.join("../share/caffeine-cli/a0lite");
    if share.join("config.json").is_file() {
        return share;
    }
    for ancestor in directory.ancestors().skip(1).take(5) {
        let candidate = ancestor.join("a0lite");
        if candidate.join("config.json").is_file() {
            return candidate;
        }
    }
    direct
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub user_home: PathBuf,
    pub state_home: PathBuf,
    pub install_root: PathBuf,
}

impl Paths {
    pub fn new(user_home: PathBuf, state_home: PathBuf, install_root: PathBuf) -> Self {
        Self {
            user_home,
            state_home,
            install_root,
        }
    }

    pub fn from_environment(install_root: PathBuf) -> Result<Self, String> {
        let user_home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .ok_or_else(|| "HOME is not set".to_owned())?;
        let state_home = match env::var_os("CAFFEINE_HOME") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => user_home.join(".caffeine-cli"),
        };
        let state_home = if state_home.is_absolute() {
            state_home
        } else {
            env::current_dir()
                .map_err(|error| error.to_string())?
                .join(state_home)
        };
        Ok(Self::new(user_home, state_home, install_root))
    }

    pub fn personal(&self, folder: &Path) -> Result<PathBuf, String> {
        if !folder.is_absolute() {
            return Err("config folder must be absolute".to_owned());
        }
        let relative = folder
            .components()
            .filter(|component| {
                !matches!(
                    component,
                    std::path::Component::Prefix(_) | std::path::Component::RootDir
                )
            })
            .collect::<PathBuf>();
        Ok(self
            .state_home
            .join("config")
            .join(relative)
            .join(".a0lite"))
    }

    pub fn projects(&self, cwd: &Path) -> Result<Vec<PathBuf>, String> {
        if !cwd.is_absolute() {
            return Err("working directory must be absolute".to_owned());
        }
        Ok(cwd
            .ancestors()
            .filter(|folder| {
                folder.join("AGENTS.md").is_file()
                    || (folder.join(".a0lite") != self.state_home
                        && folder.join(".a0lite").is_dir())
                    || (folder != &self.user_home && folder.join(".agents/skills").is_dir())
            })
            .map(Path::to_path_buf)
            .collect())
    }

    pub fn trust_answers(&self) -> Map<String, Value> {
        fs::read_to_string(self.state_home.join("trust.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn set_trust(&self, project: &Path, trusted: bool) -> Result<(), String> {
        if !project.is_absolute() {
            return Err("trusted project path must be absolute".to_owned());
        }
        match fs::symlink_metadata(&self.state_home) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("CAFFEINE_HOME must be a real directory, not a symlink".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(&self.state_home)
                    .map_err(|error| format!("{}: {error}", self.state_home.display()))?;
            }
            Err(error) => return Err(format!("{}: {error}", self.state_home.display())),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.state_home, fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("{}: {error}", self.state_home.display()))?;
        }
        let mut answers = self.trust_answers();
        answers.insert(project.to_string_lossy().into_owned(), Value::Bool(trusted));
        let contents = serde_json::to_vec_pretty(&Value::Object(answers))
            .map_err(|error| error.to_string())?;
        crate::atomic_file::write(&self.state_home.join("trust.json"), &contents)
            .map_err(|error| format!("{}: {error}", self.state_home.display()))
    }

    pub fn roots(
        &self,
        cwd: &Path,
        trust: &Map<String, Value>,
        skills: bool,
    ) -> Result<Vec<PathBuf>, String> {
        let projects = self.projects(cwd)?;
        let trusted = projects
            .into_iter()
            .filter(|folder| {
                trust
                    .get(&folder.to_string_lossy().into_owned())
                    .and_then(Value::as_bool)
                    == Some(true)
            })
            .collect::<Vec<_>>();
        let mut roots = Vec::new();

        for folder in cwd.ancestors() {
            let personal = self.personal(folder)?;
            if personal.is_dir() {
                roots.push(personal);
            }
            if trusted.iter().any(|project| project == folder) {
                let shared = folder.join(".a0lite");
                if shared != self.state_home && shared.is_dir() {
                    roots.push(shared);
                }
                if skills && folder != self.user_home && folder.join(".agents").is_dir() {
                    roots.push(folder.join(".agents"));
                }
            }
        }
        if skills && self.user_home.join(".agents").is_dir() {
            roots.push(self.user_home.join(".agents"));
        }
        if self.install_root.is_dir() {
            roots.push(self.install_root.clone());
        }
        Ok(roots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            let path = env::temp_dir().join(format!(
                "a0lite-path-test-{}-{stamp}-{sequence}",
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

    #[test]
    fn personal_root_mirrors_absolute_folder_paths() -> std::io::Result<()> {
        let temp = TempDirectory::new()?;
        let paths = Paths::new(
            temp.0.join("user"),
            temp.0.join("state"),
            temp.0.join("install"),
        );
        assert_eq!(
            paths.personal(Path::new("/")),
            Ok(temp.0.join("state/config/.a0lite"))
        );
        assert_eq!(
            paths.personal(Path::new("/work/project")),
            Ok(temp.0.join("state/config/work/project/.a0lite"))
        );
        assert!(paths.personal(Path::new("work/project")).is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn personal_root_removes_the_windows_drive_anchor() -> std::io::Result<()> {
        let temp = TempDirectory::new()?;
        let paths = Paths::new(
            temp.0.join("user"),
            temp.0.join("state"),
            temp.0.join("install"),
        );
        assert_eq!(
            paths.personal(Path::new(r"C:\work\project")),
            Ok(temp.0.join(r"state\config\work\project\.a0lite"))
        );
        Ok(())
    }

    #[test]
    fn roots_are_closest_first_and_include_only_trusted_project_config()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDirectory::new()?;
        let user_home = temp.0.join("user");
        let state_home = user_home.join(".a0lite");
        let install_root = temp.0.join("install");
        let workspace = temp.0.join("work/project");
        let parent = temp.0.join("work");
        let personal = state_home
            .join("config")
            .join(workspace.strip_prefix("/").expect("absolute test path"))
            .join(".a0lite");
        let global = state_home.join("config/.a0lite");
        let shared_project = workspace.join(".a0lite");
        let shared_parent = parent.join(".a0lite");
        for folder in [
            &workspace,
            &personal,
            &global,
            &shared_project,
            &shared_parent,
            &install_root,
        ] {
            fs::create_dir_all(folder)?;
        }
        fs::write(workspace.join("AGENTS.md"), "")?;
        let paths = Paths::new(user_home, state_home, install_root.clone());
        let trust = Map::new();
        assert_eq!(
            paths.roots(&workspace, &trust, false)?,
            [personal.clone(), global.clone(), install_root.clone()]
        );

        let mut trust = Map::new();
        trust.insert(workspace.to_string_lossy().into_owned(), Value::Bool(true));
        trust.insert(parent.to_string_lossy().into_owned(), Value::Bool(true));
        assert_eq!(
            paths.roots(&workspace, &trust, false)?,
            [
                personal,
                shared_project,
                shared_parent,
                global,
                install_root
            ]
        );
        Ok(())
    }

    #[test]
    fn project_detection_excludes_instance_home_and_global_skills()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDirectory::new()?;
        let user_home = temp.0.join("user");
        let state_home = user_home.join(".a0lite");
        let cwd = user_home.join("work");
        fs::create_dir_all(state_home.join(".agents/skills"))?;
        fs::create_dir_all(cwd.join(".agents/skills"))?;
        let paths = Paths::new(
            user_home.clone(),
            state_home.clone(),
            temp.0.join("install"),
        );

        let projects = paths.projects(&cwd)?;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0], cwd);
        assert_eq!(
            paths.roots(&cwd, &Map::new(), true)?,
            [user_home.join(".agents"), paths.install_root]
                .into_iter()
                .filter(|path| path.is_dir())
                .collect::<Vec<_>>()
        );
        Ok(())
    }
}
