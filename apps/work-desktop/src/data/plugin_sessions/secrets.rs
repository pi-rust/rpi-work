//! Plugins select an alias and a reviewed HTTPS endpoint. The token file is selected natively.
use super::persistent::Access;
use crate::data::plugin_project::network;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const SERVICE: &str = "com.pirust.workrpi.plugin-bearer.v1";
const UNAVAILABLE: &str = "凭据不可用或系统凭据库拒绝访问。";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Credential {
    alias: String,
    url: String,
    #[serde(skip)]
    pub file: Option<PathBuf>,
}
impl Credential {
    pub(super) fn valid(&self) -> bool {
        work_plugin_api::is_plugin_id(&self.alias)
            && network::parse(&self.url).is_ok_and(|u| u.query().is_none())
    }
    pub(super) fn review(&self, action: &str) -> String {
        format!(
            "{action}\n凭据名称 {}\n仅限 {}\n插件无法读取凭据内容。",
            self.alias, self.url
        )
    }
    fn account(&self, digest: &str, project: &str, root: &str) -> String {
        work_plugin_api::Archive::digest(
            json!([digest, project, root, self.alias, self.url])
                .to_string()
                .as_bytes(),
        )
    }
    pub(super) async fn perform<F: Future<Output = Result<(), String>>>(
        self,
        access: Access,
        admit: impl Fn() -> F,
    ) -> Result<Value, String> {
        let account = self.account(&access.digest, &access.project, &access.root);
        let path = self.file;
        let grant = access.clone();
        let secret = tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(SERVICE, &account).map_err(|_| UNAVAILABLE)?;
            let _admission = grant.grant()?;
            match grant.capability.as_str() {
                "desktop.secrets.request" => {
                    let token = selected(path.as_deref().ok_or("未选择凭据文件。")?)?;
                    entry.set_secret(&token).map_err(|_| UNAVAILABLE)?;
                    Ok(None)
                }
                "desktop.secrets.revoke" => match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => Ok(None),
                    Err(_) => Err(UNAVAILABLE.to_owned()),
                },
                "desktop.secrets.use" => Ok(Some(Zeroizing::new(
                    entry.get_secret().map_err(|_| UNAVAILABLE)?,
                ))),
                _ => Err("无效凭据操作。".to_owned()),
            }
        })
        .await
        .map_err(|_| UNAVAILABLE)??;
        if let Some(token) = secret {
            let request = network::request(&self.url)
                .await?
                .bearer_auth(bearer(&token)?);
            admit().await?;
            let response = request.send().await.map_err(|_| "凭据请求失败。")?;
            return Ok(json!({"status":response.status().as_u16()}));
        }
        Ok(if access.capability == "desktop.secrets.request" {
            json!({"stored":true})
        } else {
            json!({"revoked":true})
        })
    }
}
fn bearer(token: &[u8]) -> Result<&str, String> {
    if token.is_empty() || token.len() > 4096 || !token.iter().all(u8::is_ascii_graphic) {
        return Err("需要单行 Bearer 令牌。".into());
    }
    std::str::from_utf8(token).map_err(|_| UNAVAILABLE.into())
}
fn selected(path: &Path) -> Result<Zeroizing<Vec<u8>>, String> {
    if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= 4098) {
        return Err("请选择常规的单行令牌文件。".into());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    File::open(path)
        .and_then(|file| file.take(4099).read_to_end(&mut bytes))
        .map_err(|_| UNAVAILABLE)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    bearer(&bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_project_and_archive_are_part_of_credential_identity() {
        let mut request: Credential =
            serde_json::from_value(json!({"alias":"test","url":"https://api.example.com/v1/ping"}))
                .unwrap();
        assert!(request.valid());
        let id = request.account("a", "p", "/root");
        assert_ne!(id, request.account("b", "p", "/root"));
        assert_ne!(id, request.account("a", "q", "/root"));
        request.url.push('2');
        assert_ne!(id, request.account("a", "p", "/root"));
        request.url.push_str("?key=test");
        assert!(!request.valid());
        assert!(
            serde_json::from_value::<Credential>(
                json!({"alias":"test","url":"https://api.example.com/","file":"/private"})
            )
            .is_err()
        );
    }
    #[test]
    fn selected_file_is_bounded_and_never_part_of_the_plugin_result() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token");
        for bad in ["".to_owned(), "one\ntwo".to_owned(), "a".repeat(4097)] {
            fs::write(&path, bad).unwrap();
            assert!(selected(&path).is_err());
        }
        fs::write(&path, "fixture-value\r\n").unwrap();
        let token = selected(&path).unwrap();
        let entry =
            keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default());
        entry.set_secret(&token).unwrap();
        assert_eq!(
            bearer(&entry.get_secret().unwrap()).unwrap(),
            "fixture-value"
        );
        entry.delete_credential().unwrap();
        assert!(entry.get_secret().is_err());
    }
}
