use serde_json::{Value, json};
use std::fs::File;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const ID_LIMIT: usize = 32;
const CHAT_FILE_LIMIT: u64 = 16 * 1024 * 1024;
const CHAT_CONFIG_LIMIT: u64 = 1024 * 1024;
const MESSAGE_LIMIT: usize = 10_000;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct Chat {
    pub id: String,
    pub messages: Vec<Value>,
    pub settings: serde_json::Map<String, Value>,
    metadata: serde_json::Map<String, Value>,
    folder: PathBuf,
    _lock: File,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatInfo {
    pub id: String,
    pub created_at: u64,
    pub updated_at: Option<u64>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub title: Option<String>,
    pub turns: u64,
    pub usage: Option<Value>,
}

impl Chat {
    pub fn create(state_home: &Path, cwd: &Path) -> Result<Self, String> {
        match fs::symlink_metadata(state_home) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("CAFFEINE_HOME must be a real directory, not a symlink".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(state_home)
                    .map_err(|error| format!("{}: {error}", state_home.display()))?;
            }
            Err(error) => return Err(format!("{}: {error}", state_home.display())),
        }
        let root = chat_root(state_home)?;
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("chat storage root must be a real directory".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&root).map_err(|error| format!("{}: {error}", root.display()))?;
            }
            Err(error) => return Err(format!("{}: {error}", root.display())),
        }
        set_private_dir(&root)?;
        for _ in 0..8 {
            let id = new_id();
            let folder = root.join(&id);
            match fs::create_dir(&folder) {
                Ok(()) => {
                    set_private_dir(&folder)?;
                    let lock = acquire_chat_lock(&root, &id)?;
                    let created = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    let metadata = json!({
                        "version":1,
                        "id":id,
                        "created_at":created,
                        "updated_at":created,
                        "cwd":cwd.to_string_lossy()
                    });
                    write_atomic(
                        &folder.join("meta.json"),
                        &serde_json::to_vec(&metadata).map_err(|error| error.to_string())?,
                    )?;
                    return Ok(Self {
                        id,
                        messages: Vec::new(),
                        settings: serde_json::Map::new(),
                        metadata: metadata
                            .as_object()
                            .cloned()
                            .expect("chat metadata is an object"),
                        folder,
                        _lock: lock,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("{}: {error}", folder.display())),
            }
        }
        Err("could not allocate a unique chat ID".to_owned())
    }

    pub fn open(state_home: &Path, id: &str) -> Result<Self, String> {
        if !valid_id(id) {
            return Err("chat ID must contain 1 to 32 ASCII letters or digits".to_owned());
        }
        let root = chat_root(state_home)?;
        reject_symlink(&root)?;
        let folder = root.join(id);
        reject_symlink(&folder)?;
        if !fs::symlink_metadata(&folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?
            .is_dir()
        {
            return Err("chat path must be a directory".to_owned());
        }
        let lock = acquire_chat_lock(&root, id)?;
        let metadata_file = folder.join("meta.json");
        reject_symlink(&metadata_file)?;
        let metadata = read_limited(&metadata_file)?;
        let metadata: Value = serde_json::from_slice(&metadata)
            .map_err(|error| format!("invalid chat metadata: {error}"))?;
        if metadata.get("version").and_then(Value::as_u64) != Some(1)
            || metadata.get("id").and_then(Value::as_str) != Some(id)
        {
            return Err("chat metadata does not match its ID or supported version".to_owned());
        }
        let metadata = metadata
            .as_object()
            .cloned()
            .ok_or_else(|| "chat metadata must be a JSON object".to_owned())?;
        let settings = read_chat_settings(&folder)?;
        let messages_file = folder.join("messages.jsonl");
        match fs::symlink_metadata(&messages_file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    id: id.to_owned(),
                    messages: Vec::new(),
                    settings,
                    metadata,
                    folder,
                    _lock: lock,
                });
            }
            Err(error) => return Err(format!("{}: {error}", messages_file.display())),
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err("chat history must be a regular file".to_owned());
            }
            Ok(_) => {}
        }
        let contents = read_limited(&messages_file)?;
        let contents = std::str::from_utf8(&contents)
            .map_err(|error| format!("chat history is not UTF-8: {error}"))?;
        let mut messages = Vec::new();
        for line in contents.split_terminator('\n') {
            if line.is_empty() || messages.len() >= MESSAGE_LIMIT {
                return Err("chat history is empty-lined or exceeds the message limit".to_owned());
            }
            let message: Value = serde_json::from_str(line)
                .map_err(|error| format!("invalid chat history: {error}"))?;
            if !message.is_object() || message.get("role").and_then(Value::as_str).is_none() {
                return Err("chat history contains an invalid message".to_owned());
            }
            messages.push(message);
        }
        Ok(Self {
            id: id.to_owned(),
            messages,
            settings,
            metadata,
            folder,
            _lock: lock,
        })
    }

    pub fn save(&mut self) -> Result<(), String> {
        if self.messages.len() > MESSAGE_LIMIT {
            return Err("chat history exceeds the 10,000 message limit".to_owned());
        }
        validate_tool_pairs(&self.messages)?;
        let mut contents = Vec::new();
        for message in &self.messages {
            if !message.is_object() || message.get("role").and_then(Value::as_str).is_none() {
                return Err("refusing to persist an invalid chat message".to_owned());
            }
            serde_json::to_writer(&mut contents, message).map_err(|error| error.to_string())?;
            contents.push(b'\n');
            if contents.len() as u64 > CHAT_FILE_LIMIT {
                return Err("chat history exceeds the 16 MiB limit".to_owned());
            }
        }
        write_atomic(&self.folder.join("messages.jsonl"), &contents)?;
        self.metadata
            .insert("updated_at".to_owned(), json!(unix_time()));
        let metadata = serde_json::to_vec(&Value::Object(self.metadata.clone()))
            .map_err(|error| error.to_string())?;
        if metadata.len() as u64 > CHAT_CONFIG_LIMIT {
            return Err("chat metadata exceeds the 1 MiB limit".to_owned());
        }
        write_atomic(&self.folder.join("meta.json"), &metadata)
    }

    pub fn record_turn(&mut self, provider: &str, model: &str, usage: &Value) {
        self.metadata.insert("provider".to_owned(), json!(provider));
        self.metadata.insert("model".to_owned(), json!(model));
        let turns = self
            .metadata
            .get("turns")
            .and_then(Value::as_u64)
            .unwrap_or_default()
            .saturating_add(1);
        self.metadata.insert("turns".to_owned(), json!(turns));
        if let Some(usage) = usage.as_object() {
            let mut total = self
                .metadata
                .get("usage")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (key, value) in usage {
                if let Some(number) = value.as_u64() {
                    let sum = total
                        .get(key)
                        .and_then(Value::as_u64)
                        .unwrap_or_default()
                        .saturating_add(number);
                    total.insert(key.clone(), json!(sum));
                }
            }
            if !total.is_empty() {
                self.metadata
                    .insert("usage".to_owned(), Value::Object(total));
            }
        }
    }

    pub fn goal(&self) -> Option<(String, String)> {
        let goal = self.metadata.get("goal")?.as_object()?;
        let text = goal.get("text")?.as_str()?.to_owned();
        let state = goal.get("state")?.as_str()?.to_owned();
        Some((text, state))
    }

    pub fn set_goal(&mut self, goal: Option<(&str, &str)>) {
        match goal {
            Some((text, state)) => {
                self.metadata
                    .insert("goal".to_owned(), json!({"text": text, "state": state}));
            }
            None => {
                self.metadata.remove("goal");
            }
        }
    }

    pub fn title(&self) -> Option<&str> {
        self.metadata.get("title").and_then(Value::as_str)
    }

    pub fn set_title(&mut self, title: Option<&str>) {
        match title.map(str::trim).filter(|title| !title.is_empty()) {
            Some(title) => {
                self.metadata.insert("title".to_owned(), json!(title));
            }
            None => {
                self.metadata.remove("title");
            }
        }
    }

    pub fn save_settings(
        &mut self,
        settings: serde_json::Map<String, Value>,
    ) -> Result<(), String> {
        let mut contents = serde_json::to_vec_pretty(&Value::Object(settings.clone()))
            .map_err(|error| error.to_string())?;
        contents.push(b'\n');
        if contents.len() as u64 > CHAT_CONFIG_LIMIT {
            return Err("chat settings exceed the 1 MiB limit".to_owned());
        }
        write_atomic(&self.folder.join("config.json"), &contents)?;
        self.settings = settings;
        Ok(())
    }
}

fn validate_tool_pairs(messages: &[Value]) -> Result<(), String> {
    let mut awaiting: Vec<String> = Vec::new();
    for message in messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if role == "tool" {
            if let Some(id) = message.get("tool_call_id").and_then(Value::as_str)
                && let Some(index) = awaiting.iter().position(|pending| pending == id)
            {
                awaiting.remove(index);
            }
            continue;
        }
        if !awaiting.is_empty() {
            return Err("refusing to persist a chat with an unanswered tool call".to_owned());
        }
        if role == "assistant"
            && let Some(calls) = message.get("tool_calls").and_then(Value::as_array)
        {
            for (index, call) in calls.iter().enumerate() {
                let id = call
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("call_{}", index + 1));
                awaiting.push(id);
            }
        }
    }
    if awaiting.is_empty() {
        Ok(())
    } else {
        Err("refusing to persist a chat with an unanswered tool call".to_owned())
    }
}

fn read_chat_settings(folder: &Path) -> Result<serde_json::Map<String, Value>, String> {
    let path = folder.join("config.json");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::Map::new());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{} must be a regular file", path.display()));
    }
    if metadata.len() > CHAT_CONFIG_LIMIT {
        return Err(format!("{} exceeds the 1 MiB limit", path.display()));
    }
    let data = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: Value =
        serde_json::from_slice(&data).map_err(|error| format!("{}: {error}", path.display()))?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| format!("Expected a JSON object in {}", path.display()))
}

pub fn list_chats(state_home: &Path) -> Result<Vec<ChatInfo>, String> {
    match fs::symlink_metadata(state_home) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", state_home.display())),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("CAFFEINE_HOME must be a real directory, not a symlink".to_owned());
        }
        Ok(_) => {}
    }
    let root = chat_root(state_home)?;
    match fs::symlink_metadata(&root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", root.display())),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("chat storage root must be a real directory".to_owned());
        }
        Ok(_) => {}
    }
    let mut chats = Vec::new();
    for entry in fs::read_dir(&root).map_err(|error| format!("{}: {error}", root.display()))? {
        let entry = entry.map_err(|error| format!("{}: {error}", root.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".locks" {
            continue;
        }
        if !valid_id(&name) {
            return Err(format!("invalid chat entry in {}", root.display()));
        }
        let folder = entry.path();
        let metadata = fs::symlink_metadata(&folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "{} must be a real chat directory",
                folder.display()
            ));
        }
        let metadata_path = folder.join("meta.json");
        let data = read_limited(&metadata_path)?;
        let value: Value = serde_json::from_slice(&data)
            .map_err(|error| format!("invalid chat metadata: {error}"))?;
        if value.get("version").and_then(Value::as_u64) != Some(1)
            || value.get("id").and_then(Value::as_str) != Some(name.as_str())
        {
            return Err(format!("chat metadata does not match its ID: {name}"));
        }
        let created_at = value
            .get("created_at")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("chat metadata has no valid creation time: {name}"))?;
        chats.push(ChatInfo {
            id: name,
            created_at,
            updated_at: value.get("updated_at").and_then(Value::as_u64),
            provider: value
                .get("provider")
                .and_then(Value::as_str)
                .map(str::to_owned),
            model: value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned),
            title: value
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned),
            turns: value
                .get("turns")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
            usage: value.get("usage").cloned(),
        });
    }
    chats.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    Ok(chats)
}

pub fn clear_chat(state_home: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("chat ID must contain 1 to 32 ASCII letters or digits".to_owned());
    }
    let root = chat_root(state_home)?;
    reject_symlink(&root)?;
    let folder = root.join(id);
    reject_symlink(&folder)?;
    if !fs::symlink_metadata(&folder)
        .map_err(|error| format!("{}: {error}", folder.display()))?
        .is_dir()
    {
        return Err("chat path must be a directory".to_owned());
    }
    let _lock = acquire_chat_lock(&root, id)?;
    let metadata_path = folder.join("meta.json");
    let metadata = read_limited(&metadata_path)?;
    let metadata: Value = serde_json::from_slice(&metadata)
        .map_err(|error| format!("invalid chat metadata: {error}"))?;
    if metadata.get("version").and_then(Value::as_u64) != Some(1)
        || metadata.get("id").and_then(Value::as_str) != Some(id)
    {
        return Err("chat metadata does not match its ID or supported version".to_owned());
    }
    fs::remove_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    sync_directory(&root).map_err(|error| format!("{}: {error}", root.display()))
}

fn acquire_chat_lock(root: &Path, id: &str) -> Result<File, String> {
    let lock_root = root.join(".locks");
    match fs::symlink_metadata(&lock_root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("chat lock root must be a real directory".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&lock_root)
                .map_err(|error| format!("{}: {error}", lock_root.display()))?;
            set_private_dir(&lock_root)?;
        }
        Err(error) => return Err(format!("{}: {error}", lock_root.display())),
    }
    let path = lock_root.join(format!("{id}.lock"));
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("chat lock must be a regular file".to_owned());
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
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err(format!("chat {id} is already open"));
        }
        Err(std::fs::TryLockError::Error(error)) => {
            return Err(format!("could not lock chat {id}: {error}"));
        }
    }
    Ok(file)
}

fn chat_root(state_home: &Path) -> Result<PathBuf, String> {
    let state = fs::symlink_metadata(state_home)
        .map_err(|error| format!("{}: {error}", state_home.display()))?;
    if state.file_type().is_symlink() || !state.is_dir() {
        return Err("CAFFEINE_HOME must be a real directory, not a symlink".to_owned());
    }
    Ok(state_home.join("chats"))
}

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{:x}{:x}{:x}", nanos, std::process::id(), sequence)
}

fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= ID_LIMIT && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{} must be a regular file", path.display()));
    }
    if metadata.len() > CHAT_FILE_LIMIT {
        return Err(format!("{} exceeds the 16 MiB limit", path.display()));
    }
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(format!("{} must not be a symlink", path.display()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    crate::atomic_file::write(path, contents)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> Result<(), std::io::Error> {
    File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(unix)]
fn set_private_dir(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(unix))]
fn set_private_dir(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Chat, clear_chat, list_chats};
    use serde_json::{Value, json};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new() -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "caffeine-chat-store-{}-{nanos}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_rejects_unanswered_tool_calls_and_accepts_matching_results() {
        let temp = TempDir::new();
        let mut chat = Chat::create(&temp.0.join("state"), &temp.0).unwrap();
        chat.messages.push(json!({"role":"user","content":"run"}));
        chat.messages.push(json!({"role":"assistant","content":"","tool_calls":[{"id":"call_1","type":"function","function":{"name":"terminal","arguments":"{\"command\":\"true\"}"}}]}));
        assert!(chat.save().unwrap_err().contains("unanswered tool call"));
        chat.messages
            .push(json!({"role":"tool","tool_call_id":"call_1","content":"ok"}));
        chat.save().unwrap();
        chat.messages.push(json!({"role":"user","content":"next"}));
        assert!(chat.save().is_ok());
    }

    #[test]
    fn chat_messages_round_trip_as_private_jsonl() {
        let temp = TempDir::new();
        let cwd = temp.0.join("work");
        fs::create_dir(&cwd).unwrap();
        let mut chat = Chat::create(&temp.0.join("state"), &cwd).unwrap();
        chat.messages
            .push(json!({"role":"system","content":"private prompt"}));
        chat.messages.push(json!({"role":"user","content":"hello"}));
        chat.save().unwrap();
        chat.messages
            .push(json!({"role":"assistant","content":"world"}));
        chat.save().unwrap();
        let id = chat.id.clone();
        let expected = chat.messages.clone();
        drop(chat);
        let loaded = Chat::open(&temp.0.join("state"), &id).unwrap();
        assert_eq!(loaded.messages, expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&loaded.folder).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(loaded.folder.join("messages.jsonl"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn chat_settings_round_trip_as_private_json() {
        let temp = TempDir::new();
        let mut chat = Chat::create(&temp.0.join("state"), &temp.0).unwrap();
        let expected = json!({"provider":"local","params":{"temperature":0.2}});
        chat.save_settings(expected.as_object().unwrap().clone())
            .unwrap();
        let id = chat.id.clone();
        drop(chat);
        let loaded = Chat::open(&temp.0.join("state"), &id).unwrap();
        assert_eq!(Value::Object(loaded.settings.clone()), expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(loaded.folder.join("config.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn chat_open_rejects_invalid_or_unsafe_local_settings() {
        let temp = TempDir::new();
        let state = temp.0.join("state");
        let chat = Chat::create(&state, &temp.0).unwrap();
        let id = chat.id.clone();
        fs::write(chat.folder.join("config.json"), b"[]").unwrap();
        drop(chat);
        assert!(Chat::open(&state, &id).unwrap_err().contains("JSON object"));
        #[cfg(unix)]
        {
            let config = state.join("chats").join(&id).join("config.json");
            fs::remove_file(&config).unwrap();
            let outside = temp.0.join("outside.json");
            fs::write(&outside, b"{}").unwrap();
            std::os::unix::fs::symlink(outside, &config).unwrap();
            assert!(
                Chat::open(&state, &id)
                    .unwrap_err()
                    .contains("regular file")
            );
        }
    }

    #[test]
    fn chat_open_rejects_invalid_ids_and_symlinked_chat_directories() {
        let temp = TempDir::new();
        assert!(Chat::open(&temp.0, "../outside").is_err());
        let outside = temp.0.join("outside");
        fs::create_dir(&outside).unwrap();
        let root = temp.0.join("chats");
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("aaaaaaaaaa")).unwrap();
        #[cfg(unix)]
        assert!(
            Chat::open(&temp.0, "aaaaaaaaaa")
                .unwrap_err()
                .contains("symlink")
        );
    }

    #[test]
    fn chat_listing_and_clear_are_scoped_to_valid_chat_ids() {
        let temp = TempDir::new();
        let state = temp.0.join("state");
        let first = Chat::create(&state, &temp.0).unwrap();
        let second = Chat::create(&state, &temp.0).unwrap();
        assert_eq!(list_chats(&state).unwrap().len(), 2);
        let first_id = first.id.clone();
        drop(first);
        clear_chat(&state, &first_id).unwrap();
        let remaining = list_chats(&state).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, second.id);
        assert!(Chat::open(&state, &first_id).is_err());
        assert!(clear_chat(&state, "../outside").is_err());
    }

    #[test]
    fn corrupted_history_can_be_removed_by_explicit_chat_id() {
        let temp = TempDir::new();
        let state = temp.0.join("state");
        let chat = Chat::create(&state, &temp.0).unwrap();
        fs::write(chat.folder.join("messages.jsonl"), b"{broken\n").unwrap();
        let id = chat.id.clone();
        assert!(
            Chat::open(&state, &id)
                .unwrap_err()
                .to_string()
                .contains("already open")
        );
        drop(chat);
        assert!(Chat::open(&state, &id).is_err());
        clear_chat(&state, &id).unwrap();
        assert!(list_chats(&state).unwrap().is_empty());
    }

    #[test]
    fn only_one_process_can_hold_a_chat_at_a_time() {
        let temp = TempDir::new();
        let state = temp.0.join("state");
        let chat = Chat::create(&state, &temp.0).unwrap();
        let error = Chat::open(&state, &chat.id).unwrap_err();
        assert!(error.to_string().contains("already open"));
        assert!(
            clear_chat(&state, &chat.id)
                .unwrap_err()
                .contains("already open")
        );
        let id = chat.id.clone();
        drop(chat);
        let resumed = Chat::open(&state, &id).unwrap();
        assert_eq!(resumed.id, id);
    }
}
