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
    /// Base URL of the remote Vercel relay used by Claude/MCP clients.
    /// Empty disables the relay worker auto-start.
    pub relay_url: String,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            pipe_name: "iris_bridge".to_string(),
            autostart: false,
            relay_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserConfig {
    /// CDP port for the dedicated Iris-managed browser profile.
    pub cdp_port: u16,
    /// Optional browser executable; empty auto-detects Edge/Chrome.
    pub executable: String,
    /// Domain allowlist: exact host, `*.example.com`, or `*` for any
    /// http/https domain. Non-web schemes are always rejected.
    pub allowed_domains: Vec<String>,
    /// Launch the managed browser headless (no visible window).
    pub headless: bool,
    /// Navigation/capture timeout in milliseconds.
    pub timeout_ms: u64,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            cdp_port: 9222,
            executable: String::new(),
            allowed_domains: vec!["*".to_string()],
            headless: true,
            timeout_ms: 15_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    /// Allowed application executables (e.g. `notepad.exe`) or `*`.
    pub allowed_apps: Vec<String>,
    /// UI Automation operation timeout in milliseconds.
    pub timeout_ms: u64,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            allowed_apps: vec!["*".to_string()],
            timeout_ms: 10_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextConfig {
    /// Maximum number of newest messages considered for a request.
    pub history_limit: usize,
    /// Maximum relevant memory items injected into the system prompt.
    pub memory_limit: usize,
    /// Soft character budget for conversation history sent to providers.
    pub max_chars: usize,
    /// Newest messages always kept even when the budget is tight.
    pub keep_recent_messages: usize,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            history_limit: 40,
            memory_limit: 5,
            max_chars: 48_000,
            keep_recent_messages: 8,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct IrisConfig {
    pub workspace: WorkspaceConfig,
    pub permissions: PermissionConfig,
    pub providers: ProvidersConfig,
    pub browser: BrowserConfig,
    pub desktop: DesktopConfig,
    pub context: ContextConfig,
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
        browser: BrowserConfig::default(),
        desktop: DesktopConfig::default(),
        context: ContextConfig::default(),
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
        assert_eq!(config.browser.allowed_domains, vec!["*".to_string()]);
        assert_eq!(config.desktop.allowed_apps, vec!["*".to_string()]);
        assert!(config.context.max_chars >= 10_000);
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
