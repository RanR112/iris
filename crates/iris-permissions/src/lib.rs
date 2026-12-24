//! Shared permission policy, workspace allowlist, and approval decision model.
//! Every execution path (UI, MCP, external agents) goes through this crate.

use std::path::{Component, Path, PathBuf};

use iris_common::{IrisConfig, PermissionAction, PermissionConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    FilesystemRead,
    FilesystemWrite,
    Terminal,
    GitRead,
    GitWrite,
    Browser,
    Desktop,
}

impl ToolCategory {
    pub fn policy_key(self) -> &'static str {
        match self {
            Self::FilesystemRead => "filesystem_read",
            Self::FilesystemWrite => "filesystem_write",
            Self::Terminal => "terminal",
            Self::GitRead => "git_read",
            Self::GitWrite => "git_write",
            Self::Browser => "browser",
            Self::Desktop => "desktop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

impl RiskLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    NeedsApproval,
    Denied,
}

#[derive(Debug, thiserror::Error)]
pub enum PermissionError {
    #[error("no workspace root configured")]
    NoWorkspace,
    #[error("path is outside the workspace allowlist: {0}")]
    OutsideWorkspace(String),
    #[error("path traversal is not allowed: {0}")]
    PathTraversal(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct PermissionManager {
    config: PermissionConfig,
    roots: Vec<PathBuf>,
}

impl PermissionManager {
    pub fn from_config(config: &IrisConfig) -> Result<Self, PermissionError> {
        let mut roots = Vec::new();
        for raw in &config.workspace.roots {
            let path = PathBuf::from(raw);
            std::fs::create_dir_all(&path)?;
            roots.push(std::fs::canonicalize(&path)?);
        }
        Ok(Self {
            config: config.permissions.clone(),
            roots,
        })
    }

    pub fn workspace_roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn permission_config(&self) -> &PermissionConfig {
        &self.config
    }

    pub fn primary_root(&self) -> Option<&Path> {
        self.roots.first().map(PathBuf::as_path)
    }

    pub fn policy(&self, category: ToolCategory) -> PermissionAction {
        match category {
            ToolCategory::FilesystemRead => self.config.filesystem_read,
            ToolCategory::FilesystemWrite => self.config.filesystem_write,
            ToolCategory::Terminal => self.config.terminal,
            ToolCategory::GitRead => self.config.git_read,
            ToolCategory::GitWrite => self.config.git_write,
            ToolCategory::Browser => self.config.browser,
            ToolCategory::Desktop => self.config.desktop,
        }
    }

    pub fn evaluate(&self, category: ToolCategory) -> Decision {
        match self.policy(category) {
            PermissionAction::Allow => Decision::Allowed,
            PermissionAction::Ask => Decision::NeedsApproval,
            PermissionAction::Deny => Decision::Denied,
        }
    }

    /// Resolve `path` (relative paths are resolved against the primary
    /// workspace root) and verify it stays inside an allowlisted root.
    /// Works for both existing and not-yet-existing paths.
    pub fn validate_path(&self, path: &Path) -> Result<PathBuf, PermissionError> {
        if self.roots.is_empty() {
            return Err(PermissionError::NoWorkspace);
        }
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(PermissionError::PathTraversal(path.display().to_string()));
        }
        let raw = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.roots[0].join(path)
        };
        if raw.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(PermissionError::PathTraversal(path.display().to_string()));
        }
        let resolved = if raw.exists() {
            std::fs::canonicalize(&raw)?
        } else {
            let mut ancestor = raw.as_path();
            let mut suffix: Vec<std::ffi::OsString> = Vec::new();
            while !ancestor.exists() {
                let name = ancestor
                    .file_name()
                    .ok_or_else(|| PermissionError::InvalidPath(raw.display().to_string()))?;
                suffix.push(name.to_os_string());
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| PermissionError::InvalidPath(raw.display().to_string()))?;
            }
            let mut resolved = std::fs::canonicalize(ancestor)?;
            for part in suffix.into_iter().rev() {
                resolved.push(part);
            }
            resolved
        };
        if self.roots.iter().any(|root| resolved.starts_with(root)) {
            Ok(resolved)
        } else {
            Err(PermissionError::OutsideWorkspace(
                resolved.display().to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iris_common::PermissionConfig;

    fn manager_with_temp() -> (PermissionManager, PathBuf) {
        let root = std::env::temp_dir().join(format!("iris_perm_{}", iris_common::new_id("t")));
        std::fs::create_dir_all(&root).unwrap();
        let cfg = IrisConfig {
            workspace: iris_common::WorkspaceConfig {
                roots: vec![root.to_string_lossy().to_string()],
            },
            permissions: PermissionConfig::default(),
            ..Default::default()
        };
        (PermissionManager::from_config(&cfg).unwrap(), root)
    }

    #[test]
    fn policy_decisions_follow_config() {
        let (mgr, _root) = manager_with_temp();
        assert_eq!(
            mgr.evaluate(ToolCategory::FilesystemRead),
            Decision::Allowed
        );
        assert_eq!(
            mgr.evaluate(ToolCategory::FilesystemWrite),
            Decision::NeedsApproval
        );
        assert_eq!(
            mgr.evaluate(ToolCategory::Terminal),
            Decision::NeedsApproval
        );
    }

    #[test]
    fn workspace_allowlist_blocks_escape_and_traversal() {
        let (mgr, root) = manager_with_temp();
        let inside = root.join("notes").join("hello.txt");
        let resolved = mgr.validate_path(&inside).unwrap();
        assert!(resolved.starts_with(std::fs::canonicalize(&root).unwrap()));

        let outside = std::env::temp_dir().join("iris_outside.txt");
        assert!(matches!(
            mgr.validate_path(&outside),
            Err(PermissionError::OutsideWorkspace(_))
        ));

        assert!(matches!(
            mgr.validate_path(Path::new("../escape.txt")),
            Err(PermissionError::PathTraversal(_))
        ));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn multiple_workspace_roots_allow_each_configured_root() {
        let base =
            std::env::temp_dir().join(format!("iris_perm_multi_{}", iris_common::new_id("t")));
        let first = base.join("first");
        let second = base.join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let cfg = IrisConfig {
            workspace: iris_common::WorkspaceConfig {
                roots: vec![
                    first.to_string_lossy().to_string(),
                    second.to_string_lossy().to_string(),
                ],
            },
            permissions: PermissionConfig::default(),
            ..Default::default()
        };
        let mgr = PermissionManager::from_config(&cfg).unwrap();
        assert_eq!(mgr.workspace_roots().len(), 2);
        let inside_first = mgr.validate_path(&first.join("a.txt")).unwrap();
        let inside_second = mgr
            .validate_path(&second.join("nested").join("b.txt"))
            .unwrap();
        let first_canon = std::fs::canonicalize(&first).unwrap();
        let second_canon = std::fs::canonicalize(&second).unwrap();
        assert!(inside_first.starts_with(first_canon));
        assert!(inside_second.starts_with(second_canon));
        assert!(mgr.validate_path(&base.join("outside.txt")).is_err());
        let _ = std::fs::remove_dir_all(base);
    }
}
