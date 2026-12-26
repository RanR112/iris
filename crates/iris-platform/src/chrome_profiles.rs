//! Read-only reader for the first Chrome profiles listed in Chrome's own
//! profile menu. Only `Local State` metadata is read; Iris never reads the
//! `Cookies` database, starts Chrome, or automates browser sessions.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;

const MAX_LOCAL_STATE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeProfileSummary {
    /// Stable Chrome profile directory key (for example `Default`).
    pub profile_key: String,
    /// Profile display name from Chrome's `Local State`.
    pub name: String,
    /// Account hint stored by Chrome for this profile, if present. Used only
    /// so the user can confirm the account in the UI.
    pub account_hint: Option<String>,
}

pub fn chrome_local_state_path() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("Local"))
        })?;
    Some(
        local_app_data
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Local State"),
    )
}

/// Read the first `limit` Chrome profiles in menu order from `Local State`.
/// Profile order comes from Chrome's `profile.profiles_order`, falling back to
/// the order of `profile.info_cache` entries when no explicit order exists.
pub fn read_chrome_profiles_from(
    local_state: &Path,
    limit: usize,
) -> Result<Vec<ChromeProfileSummary>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let metadata = std::fs::metadata(local_state)
        .with_context(|| format!("Chrome Local State not found: {}", local_state.display()))?;
    if metadata.len() > MAX_LOCAL_STATE_BYTES {
        bail!(
            "Chrome Local State is unexpectedly large ({} bytes)",
            metadata.len()
        );
    }
    let bytes = std::fs::read(local_state)
        .with_context(|| format!("failed to read {}", local_state.display()))?;
    let value: Value =
        serde_json::from_slice(&bytes).context("Chrome Local State is not valid JSON")?;
    parse_chrome_profiles(&value, limit)
}

/// Default Windows Chrome location, read-only. Returns Chrome's profile menu
/// order (bounded to a safe maximum for the picker).
pub fn read_chrome_profiles() -> Result<Vec<ChromeProfileSummary>> {
    let path = chrome_local_state_path()
        .ok_or_else(|| anyhow::anyhow!("could not resolve the Chrome Local State path"))?;
    read_chrome_profiles_from(&path, 64)
}

/// Default Windows Chrome location, read-only, limited to the first N profiles.
pub fn read_first_chrome_profiles(limit: usize) -> Result<Vec<ChromeProfileSummary>> {
    let path = chrome_local_state_path()
        .ok_or_else(|| anyhow::anyhow!("could not resolve the Chrome Local State path"))?;
    read_chrome_profiles_from(&path, limit)
}

pub fn parse_chrome_profiles(root: &Value, limit: usize) -> Result<Vec<ChromeProfileSummary>> {
    let info_cache = root
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow::anyhow!("Chrome Local State has no profile.info_cache"))?;

    let ordered_keys: Vec<String> = root
        .pointer("/profile/profiles_order")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|key| info_cache.contains_key(*key))
                .map(str::to_string)
                .collect()
        })
        .filter(|keys: &Vec<String>| !keys.is_empty())
        .unwrap_or_else(|| info_cache.keys().cloned().collect());

    let mut seen = std::collections::HashSet::new();
    let mut profiles = Vec::new();
    for key in ordered_keys {
        if profiles.len() >= limit {
            break;
        }
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(info) = info_cache.get(&key) else {
            continue;
        };
        if info.get("is_ephemeral").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let name = info
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&key)
            .to_string();
        let account_hint = info
            .get("gaia_name")
            .and_then(Value::as_str)
            .or_else(|| info.get("user_name").and_then(Value::as_str))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        profiles.push(ChromeProfileSummary {
            profile_key: key,
            name,
            account_hint,
        });
    }
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follows_profiles_order_instead_of_key_order() {
        let state = json!({
            "profile": {
                "profiles_order": ["Profile 7", "Default", "Profile 2", "Profile 9", "Profile 3"],
                "info_cache": {
                    "Default": {"name": "Main", "user_name": "main@example.com"},
                    "Profile 2": {"name": "Two"},
                    "Profile 3": {"name": "Three"},
                    "Profile 7": {"name": "Seven", "gaia_name": "Seven Account"},
                    "Profile 9": {"name": "Nine"}
                }
            }
        });
        let profiles = parse_chrome_profiles(&state, 4).unwrap();
        let keys: Vec<&str> = profiles
            .iter()
            .map(|profile| profile.profile_key.as_str())
            .collect();
        assert_eq!(keys, ["Profile 7", "Default", "Profile 2", "Profile 9"]);
        assert_eq!(profiles[0].name, "Seven");
        assert_eq!(profiles[0].account_hint.as_deref(), Some("Seven Account"));
        assert_eq!(profiles[1].account_hint.as_deref(), Some("main@example.com"));
    }

    #[test]
    fn falls_back_to_info_cache_and_skips_ephemeral() {
        let state = json!({
            "profile": {
                "info_cache": {
                    "Default": {"name": "Main"},
                    "Guest Profile": {"name": "Guest", "is_ephemeral": true},
                    "Profile 1": {"name": "Work"}
                }
            }
        });
        let profiles = parse_chrome_profiles(&state, 4).unwrap();
        assert_eq!(profiles.len(), 2);
        assert!(profiles.iter().all(|p| p.profile_key != "Guest Profile"));
    }
}
