//! Local rpi MCP configuration shared by settings and desktop tools.
#[path = "mcp_config/review.rs"]
pub(super) mod review;

use super::session_storage;
use rpi_extcore::external_tools::{HttpToolServer, ToolServer};
use serde_json::{Map, Value, json};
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
    Headers,
    CredentialUnsupported,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Exposure {
    #[default]
    Fixed,
    Direct,
    Deferred,
    CodeMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Discovery {
    pub exposure: Exposure,
    pub automatic: bool,
}

impl Discovery {
    pub fn read(server: Option<&Value>) -> Self {
        let Some(server) = server else {
            return Self::default();
        };
        let exposure = match server["exposure"].as_str() {
            Some("direct") => Exposure::Direct,
            Some("deferred") => Exposure::Deferred,
            Some("codemode") => Exposure::CodeMode,
            _ => Exposure::Fixed,
        };
        Self {
            exposure,
            automatic: exposure != Exposure::Fixed && server["autoDiscover"] == true,
        }
    }

    fn apply(self, server: &mut Value) {
        if Self::read(Some(server)) == self {
            return;
        }
        match self.exposure {
            Exposure::Fixed => {
                // Omission works on old MCP clients too. Never encode fixed as codemode.
                if let Some(map) = server.as_object_mut() {
                    map.remove("exposure");
                }
            }
            Exposure::CodeMode => server["exposure"] = json!("codemode"),
            Exposure::Direct => server["exposure"] = json!("direct"),
            Exposure::Deferred => server["exposure"] = json!("deferred"),
        }
        server["autoDiscover"] = json!(self.automatic && self.exposure != Exposure::Fixed);
    }
}

pub(super) fn save(
    path: &Path,
    name: &str,
    input: &str,
    original: Option<&Value>,
    headers: Option<&Map<String, Value>>,
) -> Result<Value, ConfigError> {
    // The automation API cannot opt a server into background connections or
    // transfer an existing automatic connection to a changed endpoint.
    let mut policy = Discovery::read(original);
    if original.and_then(http_url) != Some(input.trim()) {
        policy.automatic = false;
    }
    save_settings(path, name, input, original, headers, policy)
}

// The pinned MCP adapter treats every header as a literal. It has no
// vault callback, so only public client metadata may be added to mcp.json.
fn public_headers(headers: &Map<String, Value>) -> bool {
    headers.iter().all(|(name, value)| {
        matches!(
            name.to_ascii_lowercase().as_str(),
            "accept-language" | "user-agent" | "x-client-name" | "x-client-version"
        ) && value.as_str().is_some_and(|value| {
            !value
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("bearer ")
        })
    })
}

pub(super) fn save_settings(
    path: &Path,
    name: &str,
    input: &str,
    original: Option<&Value>,
    headers: Option<&Map<String, Value>>,
    discovery: Discovery,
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
    if let Some(fields) = headers {
        let headers = fields
            .iter()
            .map(|(key, value)| {
                let value = value.as_str().ok_or(ConfigError::Headers)?;
                Ok((key.clone(), value.to_owned()))
            })
            .collect::<Result<_, ConfigError>>()?;
        ToolServer::Http(HttpToolServer {
            name: name.into(),
            url: url.to_string(),
            headers,
        })
        .validate()
        .map_err(|_| ConfigError::Headers)?;
        if !public_headers(fields) {
            return Err(ConfigError::CredentialUnsupported);
        }
    }
    let directory = path.parent().ok_or(ConfigError::Directory)?;
    fs::create_dir_all(directory).map_err(|_| ConfigError::Write)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("json.lock"))
        .map_err(|_| ConfigError::Write)?;
    let _guard = crate::file_lock::FileLock::acquire(lock).map_err(|_| ConfigError::Write)?;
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
    // Never silently forward pre-existing credentials to a different endpoint.
    if headers.is_none()
        && original.is_some_and(|server| {
            http_url(server).and_then(parse_endpoint).as_ref() != Some(&url)
                && server
                    .get("headers")
                    .is_some_and(|fields| !fields.as_object().is_some_and(public_headers))
        })
    {
        return Err(ConfigError::CredentialUnsupported);
    }
    let mut server = original.cloned().unwrap_or_else(|| json!({}));
    server["url"] = json!(url.as_str());
    if let Some(headers) = headers {
        if headers.is_empty() {
            server
                .as_object_mut()
                .ok_or(ConfigError::Read)?
                .remove("headers");
        } else {
            server["headers"] = json!(headers);
        }
    }
    discovery.apply(&mut server);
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
    fn fixed_mode_never_enrolls_a_server_in_code_execution() {
        let mut server = json!({"url":"https://example.org/mcp"});
        assert_eq!(Discovery::read(Some(&server)), Discovery::default());
        let code = Discovery {
            exposure: Exposure::CodeMode,
            automatic: true,
        };
        code.apply(&mut server);
        assert_eq!(server["exposure"], "codemode");
        assert_eq!(Discovery::read(Some(&server)), code);
        Discovery::default().apply(&mut server);
        assert!(server.get("exposure").is_none());
        assert_eq!(server["autoDiscover"], false);
    }

    #[test]
    fn discovery_requires_opt_in_and_preserves_unrelated_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let url = "https://docs.example/mcp";
        let initial = json!({"mcpServers":{"docs":{"url":url,"headers":{"X-Client-Name":"value"},"exposure":"hidden","toolPolicy":{"deny":["write"]}}}});
        session_storage::write(&path, &initial).unwrap();
        let original = &initial["mcpServers"]["docs"];
        assert_eq!(
            save(&path, "docs", url, Some(original), None).unwrap(),
            initial
        );
        let policy = Discovery {
            exposure: Exposure::Deferred,
            automatic: true,
        };
        let saved = save_settings(&path, "docs", url, Some(original), None, policy).unwrap();
        let server = &saved["mcpServers"]["docs"];
        assert_eq!(Discovery::read(Some(server)), policy);
        assert_eq!(server["headers"], original["headers"]);
        assert_eq!(server["toolPolicy"], original["toolPolicy"]);
        assert_eq!(
            save_settings(&path, "docs", url, Some(original), None, policy),
            Err(ConfigError::Changed)
        );
        let updated = save(
            &path,
            "docs",
            "https://elsewhere.example/mcp",
            Some(server),
            None,
        )
        .unwrap();
        assert_eq!(updated["mcpServers"]["docs"]["autoDiscover"], false);
    }

    #[test]
    fn invalid_or_duplicate_headers_leave_the_configuration_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let url = "https://docs.example/mcp";
        let initial = save(&path, "docs", url, None, None).unwrap();
        let original = &initial["mcpServers"]["docs"];
        for headers in [
            json!({"Bad Name": "fixture"}),
            json!({"Authorization": "first", "authorization": "second"}),
            json!({"Authorization": "Bearer fixture\r\nX-Other: wrong"}),
            json!({"Mcp-Session-Id": "fixture"}),
        ] {
            assert_eq!(
                save(&path, "docs", url, Some(original), headers.as_object()),
                Err(ConfigError::Headers),
            );
            assert_eq!(load(&path).unwrap(), initial);
        }
    }

    #[test]
    fn editing_an_endpoint_requires_clearing_legacy_credentials_and_rejects_stale_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let initial = json!({"mcpServers":{
            "http":{"url":"https://first.example/", "headers":{"Authorization":"fixture"}},
            "local":{"command":"example", "args":["stdio"]}
        }, "other":true});
        session_storage::write(&path, &initial).unwrap();
        let original = &initial["mcpServers"]["http"];
        assert_eq!(
            save(&path, "http", "https://next.example/", Some(original), None),
            Err(ConfigError::CredentialUnsupported)
        );
        assert_eq!(load(&path).unwrap(), initial);
        let updated = save(
            &path,
            "http",
            "https://next.example/",
            Some(original),
            Some(&Map::new()),
        )
        .unwrap();
        assert!(updated["mcpServers"]["http"].get("headers").is_none());
        assert_eq!(
            updated["mcpServers"]["local"],
            initial["mcpServers"]["local"]
        );
        assert_eq!(updated["other"], true);
        assert_eq!(
            save(
                &path,
                "http",
                "https://stale.example/",
                Some(original),
                None
            ),
            Err(ConfigError::Changed)
        );
        assert_eq!(
            save(&path, "http", "https://duplicate.example/", None, None),
            Err(ConfigError::Duplicate)
        );
        assert_eq!(
            save(&path, "new", "file:///tmp/file", None, None),
            Err(ConfigError::Url)
        );
        assert_eq!(load(&path).unwrap(), updated);
    }
}
