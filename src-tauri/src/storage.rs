//! Account list persistence.
//!
//! The storage file holds ONLY uuid, display name and quota cache —
//! no credentials, no cookies, no tokens. Login state lives solely in
//! the OS-protected webview data store. Writes are atomic (tmp + rename,
//! mode 0600 on Unix).
// Account list storage. No credentials, no cookies, no tokens (DESIGN 5.1).
// UUID path-traversal guard: Karina audit P0 2026-12-13.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quota {
    pub percent_used: Option<f64>,
    pub resets_at: Option<f64>,
    pub tier: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    pub quota: Option<Quota>,
    pub quota_at: Option<u64>,
}

pub fn validate_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control()) {
        return Err("invalid display name".into());
    }
    Ok(n.to_string())
}

pub fn load(dir: &Path) -> Vec<Account> {
    let raw = match std::fs::read_to_string(dir.join("storage.json")) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    // Strict UUID parse via serde: a tampered "../" id fails deserialization
    // of that entry's Uuid field and the whole file is rejected, never trusted.
    serde_json::from_str::<Vec<Account>>(&raw).unwrap_or_default()
}

pub fn save(dir: &Path, accounts: &[Account]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("storage.json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(accounts).unwrap())
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, dir.join("storage.json")).map_err(|e| e.to_string())
}

/// Profile dir for an account, guaranteed inside profiles/ (P0).
pub fn profile_dir(base: &Path, id: Uuid) -> Result<PathBuf, String> {
    let profiles = base.join("profiles");
    std::fs::create_dir_all(&profiles).map_err(|e| e.to_string())?;
    let profiles = profiles.canonicalize().map_err(|e| e.to_string())?;
    let dir = profiles.join(id.to_string());
    if dir.exists() {
        let meta = std::fs::symlink_metadata(&dir).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("profile dir is a symlink; refusing".into());
        }
        let canon = dir.canonicalize().map_err(|e| e.to_string())?;
        if !canon.starts_with(&profiles) {
            return Err("profile dir escapes profiles/; refusing".into());
        }
        return Ok(canon);
    }
    Ok(dir)
}

pub fn delete_profile(base: &Path, id: Uuid) -> Result<(), String> {
    let dir = profile_dir(base, id)?; // re-validate before delete (P0)
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    if dir.exists() {
        return Err("profile data still present after delete".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tampered_uuid_rejected() {
        let bad = r#"[{"id":"../../etc","name":"x","quota":null,"quota_at":null}]"#;
        assert!(serde_json::from_str::<Vec<Account>>(bad).is_err());
    }
    #[test]
    fn name_limits() {
        assert!(validate_name("ok").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name(&"a".repeat(41)).is_err());
    }
}
