//! Local rpi MCP configuration shared by settings and desktop tools.
use super::session_storage;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConfigError {
    Directory,
    Read,
    Link,
    Name,
    Url,
    Duplicate,
    Changed,
    Write,
}

pub(super) fn config_path() -> Result<PathBuf, ConfigError> {
    let directory = if let Some(directory) = env::var_os("RPI_CODING_AGENT_DIR") {
        PathBuf::from(directory)
    } else {
        #[allow(deprecated)] // Match the local node's agent directory on each platform.
        let home = env::home_dir().ok_or(ConfigError::Directory)?;
        home.join(".rpi").join("agent")
    };
    if !directory.is_absolute() {
        return Err(ConfigError::Directory);
    }
    Ok(directory.join("mcp.json"))
}

pub(super) fn load(path: &Path) -> Result<Value, ConfigError> {
    let mut config = session_storage::read(path)
        .map_err(|_| ConfigError::Read)?
        .unwrap_or_else(|| json!({}));
    let object = config.as_object_mut().ok_or(ConfigError::Read)?;
    let servers = object.entry("mcpServers").or_insert_with(|| json!({}));
    if !servers.is_object() {
        return Err(ConfigError::Read);
    }
    Ok(config)
}

pub(super) fn parse_endpoint(input: &str) -> Option<reqwest::Url> {
    let input = input.trim();
    if input.len() > 8192 || input.chars().any(char::is_control) {
        return None;
    }
    let url = reqwest::Url::parse(input).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

pub(super) fn save(
    path: &Path,
    name: &str,
    input: &str,
    original: Option<&Value>,
) -> Result<Value, ConfigError> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(ConfigError::Name);
    }
    let url = parse_endpoint(input).ok_or(ConfigError::Url)?;
    let directory = path.parent().ok_or(ConfigError::Directory)?;
    fs::create_dir_all(directory).map_err(|_| ConfigError::Write)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("json.lock"))
        .map_err(|_| ConfigError::Write)?;
    lock.try_lock().map_err(|_| ConfigError::Write)?;
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink()) {
        return Err(ConfigError::Link);
    }
    let mut config = load(path)?;
    let servers = config["mcpServers"]
        .as_object_mut()
        .ok_or(ConfigError::Read)?;
    if servers.get(name) != original {
        return Err(if original.is_some() {
            ConfigError::Changed
        } else {
            ConfigError::Duplicate
        });
    }
    let mut server = original.cloned().unwrap_or_else(|| json!({}));
    server["url"] = json!(url.as_str());
    servers.insert(name.into(), server);
    session_storage::write(path, &config).map_err(|_| ConfigError::Write)?;
    Ok(config)
}

pub(super) fn http_url(server: &Value) -> Option<&str> {
    if server.get("command").is_some() {
        return None;
    }
    server.get("url")?.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_an_endpoint_preserves_credentials_and_rejects_stale_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let initial = json!({"mcpServers":{
            "http":{"url":"https://first.example/", "headers":{"Authorization":"fixture"}},
            "local":{"command":"example", "args":["stdio"]}
        }, "other":true});
        session_storage::write(&path, &initial).unwrap();
        let original = &initial["mcpServers"]["http"];
        let updated = save(&path, "http", "https://next.example/", Some(original)).unwrap();
        assert_eq!(
            updated["mcpServers"]["http"]["headers"],
            original["headers"]
        );
        assert_eq!(
            updated["mcpServers"]["local"],
            initial["mcpServers"]["local"]
        );
        assert_eq!(updated["other"], true);
        assert_eq!(
            save(&path, "http", "https://stale.example/", Some(original)),
            Err(ConfigError::Changed)
        );
        assert_eq!(
            save(&path, "http", "https://duplicate.example/", None),
            Err(ConfigError::Duplicate)
        );
        assert_eq!(
            save(&path, "new", "file:///tmp/file", None),
            Err(ConfigError::Url)
        );
        assert_eq!(load(&path).unwrap(), updated);
    }
}
