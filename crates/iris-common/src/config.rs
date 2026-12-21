use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Permission outcome configured per tool category / risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PermissionAction {
    Allow,
    #[default]
    Ask,
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorkspaceConfig {
    /// Folders an agent is allowed to touch. Everything else is rejected.
    pub roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PermissionConfig {
    pub filesystem_read: PermissionAction,
    pub filesystem_write: PermissionAction,
    pub terminal: PermissionAction,
    pub git_read: PermissionAction,
    pub git_write: PermissionAction,
    pub browser: PermissionAction,
    pub desktop: PermissionAction,
}

impl Default for PermissionConfig {
    fn default() -> Self {
        Self {
            filesystem_read: PermissionAction::Allow,
            filesystem_write: PermissionAction::Ask,
            terminal: PermissionAction::Ask,
            git_read: PermissionAction::Allow,
            git_write: PermissionAction::Ask,
            browser: PermissionAction::Ask,
            desktop: PermissionAction::Ask,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProvidersConfig {
    /// Executable used by the OpenCode external runtime adapter.
    pub opencode_command: String,
    /// Executable used by the Codex CLI runtime adapter.
    pub codex_command: String,
    /// Optional OpenAI-compatible endpoint (official API/SDK path only).
    pub openai_base_url: String,
    pub openai_model: String,
    pub openai_api_key_env: String,
    /// Official Gemini API endpoint (Google AI for Developers).
    pub gemini_base_url: String,
    pub gemini_model: String,
    pub gemini_api_key_env: String,
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        Self {
            opencode_command: "opencode".to_string(),
            codex_command: "codex".to_string(),
            openai_base_url: "https://api.openai.com/v1".to_string(),
            openai_model: "gpt-4o-mini".to_string(),
            openai_api_key_env: "OPENAI_API_KEY".to_string(),
            gemini_base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            gemini_model: "gemini-2.5-flash".to_string(),
            gemini_api_key_env: "GEMINI_API_KEY".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeConfig {
    pub pipe_name: String,
    pub autostart: bool,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            pipe_name: "iris_bridge".to_string(),
            autostart: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct IrisConfig {
    pub workspace: WorkspaceConfig,
    pub permissions: PermissionConfig,
    pub providers: ProvidersConfig,
    pub active_provider: String,
    pub bridge: BridgeConfig,
}

#[derive(Debug, Clone)]
pub struct IrisPaths {
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub db_path: PathBuf,
    pub default_workspace: PathBuf,
}

/// Resolve Iris data locations. `IRIS_DATA_DIR` overrides the Windows default
/// (`%APPDATA%\Iris`), which keeps tests and development isolated.
pub fn paths() -> IrisPaths {
    let data_dir = std::env::var_os("IRIS_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Iris")))
        .unwrap_or_else(|| PathBuf::from(".iris-data"));
    let default_workspace = data_dir.join("workspace");
    IrisPaths {
        config_path: data_dir.join("config.toml"),
        db_path: data_dir.join("iris.db"),
        default_workspace,
        data_dir,
    }
}

pub fn default_config(paths: &IrisPaths) -> IrisConfig {
    IrisConfig {
        workspace: WorkspaceConfig {
            roots: vec![paths.default_workspace.to_string_lossy().to_string()],
        },
        permissions: PermissionConfig::default(),
        providers: ProvidersConfig::default(),
        active_provider: "iris-echo".to_string(),
        bridge: BridgeConfig::default(),
    }
}

/// Load config, creating a safe default file (with an isolated workspace)
/// on first run.
pub fn load_config(paths: &IrisPaths) -> Result<IrisConfig> {
    if !paths.config_path.exists() {
        let config = default_config(paths);
        save_config(paths, &config)?;
        return Ok(config);
    }
    let raw = std::fs::read_to_string(&paths.config_path)
        .with_context(|| format!("reading config {}", paths.config_path.display()))?;
    let config: IrisConfig = toml::from_str(&raw)
        .with_context(|| format!("parsing config {}", paths.config_path.display()))?;
    Ok(config)
}

pub fn save_config(paths: &IrisPaths, config: &IrisConfig) -> Result<()> {
    if let Some(parent) = paths.config_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating data dir {}", parent.display()))?;
    }
    std::fs::create_dir_all(&paths.default_workspace)
        .with_context(|| format!("creating workspace {}", paths.default_workspace.display()))?;
    let raw = toml::to_string_pretty(config).context("serializing config")?;
    std::fs::write(&paths.config_path, raw)
        .with_context(|| format!("writing config {}", paths.config_path.display()))?;
    Ok(())
}

/// Ensure every configured workspace root exists on disk.
pub fn ensure_workspace_roots(config: &IrisConfig) -> Result<()> {
    for root in &config.workspace.roots {
        std::fs::create_dir_all(Path::new(root))
            .with_context(|| format!("creating workspace root {root}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let config = IrisConfig::default();
        assert_eq!(config.permissions.filesystem_read, PermissionAction::Allow);
        assert_eq!(config.permissions.filesystem_write, PermissionAction::Ask);
        assert_eq!(config.permissions.terminal, PermissionAction::Ask);
        assert_eq!(config.permissions.git_write, PermissionAction::Ask);
    }

    #[test]
    fn config_roundtrip() {
        let dir = std::env::temp_dir().join(format!("iris_common_test_{}", crate::new_id("t")));
        let p = IrisPaths {
            data_dir: dir.clone(),
            config_path: dir.join("config.toml"),
            db_path: dir.join("iris.db"),
            default_workspace: dir.join("workspace"),
        };
        let cfg = default_config(&p);
        save_config(&p, &cfg).unwrap();
        let loaded = load_config(&p).unwrap();
        assert_eq!(loaded.active_provider, "iris-echo");
        assert_eq!(loaded.workspace.roots.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
