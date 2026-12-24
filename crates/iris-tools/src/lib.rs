//! Shared local tool registry and built-in tool implementations.
//! Every execution is bounded by the workspace allowlist from
//! `iris-permissions`; the permission *decision* is made by the caller
//! (Iris Core) so UI, MCP, and agents share one policy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use iris_common::{BrowserConfig, DesktopConfig, now_ms};
use iris_permissions::{PermissionManager, RiskLevel, ToolCategory};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub mod browser;
#[cfg(windows)]
pub mod desktop;
mod winutil;

pub(crate) const MAX_FILE_READ_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_OUTPUT_CHARS: usize = 32_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub category: ToolCategory,
    pub risk: RiskLevel,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub permissions: PermissionManager,
    pub browser: BrowserConfig,
    pub desktop: DesktopConfig,
    pub data_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool: {0}")]
    UnknownTool(String),
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),
    #[error("permission or workspace violation: {0}")]
    Access(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("command failed: {0}")]
    Command(String),
    #[error("timed out")]
    Timeout,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn descriptor(&self) -> ToolDescriptor;
    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError>;
}

#[derive(Clone)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn builtin() -> Self {
        let mut registry = Self {
            tools: HashMap::new(),
        };
        registry.register(Arc::new(ReadFileTool));
        registry.register(Arc::new(ListDirTool));
        registry.register(Arc::new(SearchFilesTool));
        registry.register(Arc::new(WriteFileTool));
        registry.register(Arc::new(DeletePathTool));
        registry.register(Arc::new(PowerShellTool));
        registry.register(Arc::new(GitStatusTool));
        registry.register(Arc::new(GitDiffTool));
        registry.register(Arc::new(GitCommitTool));
        browser::register(&mut registry);
        #[cfg(windows)]
        desktop::register(&mut registry);
        registry
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.descriptor().name.clone(), tool);
    }

    pub fn descriptors(&self) -> Vec<ToolDescriptor> {
        let mut list: Vec<_> = self.tools.values().map(|t| t.descriptor()).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    pub fn descriptor(&self, name: &str) -> Option<ToolDescriptor> {
        self.tools.get(name).map(|t| t.descriptor())
    }

    pub async fn execute(
        &self,
        name: &str,
        ctx: &ToolContext,
        args: &Value,
    ) -> Result<Value, ToolError> {
        let tool = self
            .tools
            .get(name)
            .ok_or_else(|| ToolError::UnknownTool(name.to_string()))?;
        tool.execute(ctx, args).await
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

pub(crate) fn parse_args<T: for<'de> Deserialize<'de>>(args: &Value) -> Result<T, ToolError> {
    serde_json::from_value(args.clone()).map_err(|e| ToolError::InvalidArguments(e.to_string()))
}

pub(crate) fn access(err: iris_permissions::PermissionError) -> ToolError {
    ToolError::Access(err.to_string())
}

pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push_str("\n…[output truncated]");
        out
    }
}

fn workspace_dir(ctx: &ToolContext, arg: Option<String>) -> Result<PathBuf, ToolError> {
    match arg {
        Some(path) if !path.trim().is_empty() => {
            let p = ctx
                .permissions
                .validate_path(Path::new(&path))
                .map_err(access)?;
            if !p.is_dir() {
                return Err(ToolError::InvalidArguments(format!(
                    "not a directory: {}",
                    p.display()
                )));
            }
            Ok(p)
        }
        _ => ctx
            .permissions
            .primary_root()
            .map(PathBuf::from)
            .ok_or_else(|| ToolError::Access("no workspace root configured".to_string())),
    }
}

// ---------------------------------------------------------------------------
// Filesystem tools
// ---------------------------------------------------------------------------

pub struct ReadFileTool;

#[derive(Deserialize)]
struct ReadFileArgs {
    path: String,
}

#[async_trait]
impl Tool for ReadFileTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fs.read_file".to_string(),
            description: "Read a UTF-8 text file inside the workspace.".to_string(),
            category: ToolCategory::FilesystemRead,
            risk: RiskLevel::Low,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Workspace-relative or workspace-absolute path" } },
                "required": ["path"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let ReadFileArgs { path } = parse_args(args)?;
        let resolved = ctx
            .permissions
            .validate_path(Path::new(&path))
            .map_err(access)?;
        let meta = std::fs::metadata(&resolved)?;
        if !meta.is_file() {
            return Err(ToolError::InvalidArguments(format!(
                "not a file: {}",
                resolved.display()
            )));
        }
        if meta.len() > MAX_FILE_READ_BYTES {
            return Err(ToolError::InvalidArguments(format!(
                "file too large ({} bytes, max {})",
                meta.len(),
                MAX_FILE_READ_BYTES
            )));
        }
        let content = std::fs::read_to_string(&resolved)?;
        Ok(
            json!({ "path": resolved.display().to_string(), "bytes": meta.len(), "content": content }),
        )
    }
}

pub struct ListDirTool;

#[derive(Deserialize)]
struct ListDirArgs {
    #[serde(default)]
    path: Option<String>,
}

#[async_trait]
impl Tool for ListDirTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fs.list_dir".to_string(),
            description: "List files and folders inside a workspace directory.".to_string(),
            category: ToolCategory::FilesystemRead,
            risk: RiskLevel::Low,
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Directory path; defaults to the first workspace root" } }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let ListDirArgs { path } = parse_args(args)?;
        let dir = workspace_dir(ctx, path)?;
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let metadata = entry.metadata().ok();
            let kind = match entry.file_type() {
                Ok(ft) if ft.is_dir() => "dir",
                Ok(ft) if ft.is_symlink() => "symlink",
                _ => "file",
            };
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "kind": kind,
                "size": metadata.map(|m| m.len()),
            }));
        }
        entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(json!({ "path": dir.display().to_string(), "entries": entries }))
    }
}

pub struct SearchFilesTool;

#[derive(Deserialize)]
struct SearchFilesArgs {
    query: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    max_results: Option<usize>,
}

#[async_trait]
impl Tool for SearchFilesTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fs.search".to_string(),
            description: "Search text files inside the workspace for a substring.".to_string(),
            category: ToolCategory::FilesystemRead,
            risk: RiskLevel::Low,
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "path": { "type": "string", "description": "Directory to search; defaults to the first workspace root" },
                    "max_results": { "type": "integer", "description": "Default 50" }
                },
                "required": ["query"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let SearchFilesArgs {
            query,
            path,
            max_results,
        } = parse_args(args)?;
        if query.is_empty() {
            return Err(ToolError::InvalidArguments(
                "query must not be empty".to_string(),
            ));
        }
        let dir = workspace_dir(ctx, path)?;
        let limit = max_results.unwrap_or(50).min(200);
        let query_lower = query.to_lowercase();
        let mut matches = Vec::new();
        let mut stack = vec![dir.clone()];
        while let Some(current) = stack.pop() {
            if matches.len() >= limit {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&current) else {
                continue;
            };
            for entry in entries.flatten() {
                if matches.len() >= limit {
                    break;
                }
                let Ok(ft) = entry.file_type() else { continue };
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || name == "target" || name == "node_modules" {
                    continue;
                }
                let p = entry.path();
                if ft.is_dir() {
                    stack.push(p);
                } else if ft.is_file() {
                    let Ok(meta) = entry.metadata() else { continue };
                    if meta.len() > 512 * 1024 {
                        continue;
                    }
                    let Ok(content) = std::fs::read_to_string(&p) else {
                        continue;
                    };
                    for (idx, line) in content.lines().enumerate() {
                        if line.to_lowercase().contains(&query_lower) {
                            matches.push(json!({
                                "path": p.strip_prefix(&dir).unwrap_or(&p).display().to_string(),
                                "line": idx + 1,
                                "text": truncate_chars(line.trim(), 240),
                            }));
                            if matches.len() >= limit {
                                break;
                            }
                        }
                    }
                }
            }
        }
        Ok(json!({ "query": query, "root": dir.display().to_string(), "matches": matches }))
    }
}

pub struct WriteFileTool;

#[derive(Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
    #[serde(default = "default_true")]
    create_dirs: bool,
}

fn default_true() -> bool {
    true
}

#[async_trait]
impl Tool for WriteFileTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fs.write_file".to_string(),
            description: "Create or overwrite a text file inside the workspace.".to_string(),
            category: ToolCategory::FilesystemWrite,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" },
                    "create_dirs": { "type": "boolean", "description": "Create parent folders (default true)" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let WriteFileArgs {
            path,
            content,
            create_dirs,
        } = parse_args(args)?;
        let resolved = ctx
            .permissions
            .validate_path(Path::new(&path))
            .map_err(access)?;
        if let Some(parent) = resolved.parent()
            && !parent.exists()
        {
            if !create_dirs {
                return Err(ToolError::InvalidArguments(format!(
                    "parent directory does not exist: {}",
                    parent.display()
                )));
            }
            std::fs::create_dir_all(parent)?;
        }
        let bytes = content.len();
        std::fs::write(&resolved, content)?;
        Ok(json!({ "path": resolved.display().to_string(), "bytes_written": bytes }))
    }
}

pub struct DeletePathTool;

#[derive(Deserialize)]
struct DeletePathArgs {
    path: String,
    #[serde(default)]
    recursive: bool,
}

#[async_trait]
impl Tool for DeletePathTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fs.delete_path".to_string(),
            description: "Delete a file or folder inside the workspace.".to_string(),
            category: ToolCategory::FilesystemWrite,
            risk: RiskLevel::High,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "recursive": { "type": "boolean", "description": "Required to delete a non-empty folder" }
                },
                "required": ["path"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let DeletePathArgs { path, recursive } = parse_args(args)?;
        let resolved = ctx
            .permissions
            .validate_path(Path::new(&path))
            .map_err(access)?;
        if ctx
            .permissions
            .workspace_roots()
            .iter()
            .any(|r| r == &resolved)
        {
            return Err(ToolError::Access(
                "refusing to delete a workspace root".to_string(),
            ));
        }
        if resolved.is_dir() {
            if recursive {
                std::fs::remove_dir_all(&resolved)?;
            } else {
                std::fs::remove_dir(&resolved).map_err(|e| {
                    ToolError::InvalidArguments(format!(
                        "directory not empty or cannot be removed without recursive=true: {e}"
                    ))
                })?;
            }
        } else {
            std::fs::remove_file(&resolved)?;
        }
        Ok(json!({ "path": resolved.display().to_string(), "deleted": true }))
    }
}

// ---------------------------------------------------------------------------
// Terminal tool
// ---------------------------------------------------------------------------

pub struct PowerShellTool;

#[derive(Deserialize)]
struct PowerShellArgs {
    command: String,
    #[serde(default)]
    working_dir: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

#[async_trait]
impl Tool for PowerShellTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "terminal.run_powershell".to_string(),
            description:
                "Run a PowerShell command in the workspace (requires approval by default)."
                    .to_string(),
            category: ToolCategory::Terminal,
            risk: RiskLevel::High,
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "working_dir": { "type": "string" },
                    "timeout_ms": { "type": "integer", "description": "Default 30000, max 600000" }
                },
                "required": ["command"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let PowerShellArgs {
            command,
            working_dir,
            timeout_ms,
        } = parse_args(args)?;
        if command.trim().is_empty() {
            return Err(ToolError::InvalidArguments(
                "command must not be empty".to_string(),
            ));
        }
        let dir = workspace_dir(ctx, working_dir)?;
        let timeout = Duration::from_millis(timeout_ms.unwrap_or(30_000).clamp(1_000, 600_000));
        let shell = if cfg!(windows) {
            "powershell.exe"
        } else {
            "pwsh"
        };
        let mut cmd = tokio::process::Command::new(shell);
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let started = now_ms();
        let child = cmd.spawn()?;
        let result = tokio::time::timeout(timeout, child.wait_with_output()).await;
        let duration_ms = now_ms() - started;
        match result {
            Ok(Ok(output)) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                Ok(json!({
                    "timed_out": false,
                    "exit_code": output.status.code(),
                    "stdout": truncate_chars(stdout.trim_end(), MAX_OUTPUT_CHARS),
                    "stderr": truncate_chars(stderr.trim_end(), MAX_OUTPUT_CHARS),
                    "working_dir": dir.display().to_string(),
                    "duration_ms": duration_ms,
                }))
            }
            Ok(Err(e)) => Err(ToolError::Io(e)),
            Err(_) => Ok(json!({
                "timed_out": true,
                "exit_code": Value::Null,
                "stdout": "",
                "stderr": "command timed out and was terminated",
                "working_dir": dir.display().to_string(),
                "duration_ms": duration_ms,
            })),
        }
    }
}

// ---------------------------------------------------------------------------
// Git tools (git CLI)
// ---------------------------------------------------------------------------

async fn run_git(
    ctx: &ToolContext,
    repo_path: Option<String>,
    args: &[&str],
) -> Result<Value, ToolError> {
    let dir = workspace_dir(ctx, repo_path)?;
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| ToolError::Timeout)?
    .map_err(|e| ToolError::Command(format!("failed to run git: {e}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(json!({
        "exit_code": output.status.code(),
        "stdout": truncate_chars(stdout.trim_end(), MAX_OUTPUT_CHARS),
        "stderr": truncate_chars(stderr.trim_end(), MAX_OUTPUT_CHARS),
        "repo_path": dir.display().to_string(),
    }))
}

pub struct GitStatusTool;

#[derive(Deserialize)]
struct GitRepoArgs {
    #[serde(default)]
    repo_path: Option<String>,
}

#[async_trait]
impl Tool for GitStatusTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git.status".to_string(),
            description: "Show `git status --short --branch` for a workspace repository."
                .to_string(),
            category: ToolCategory::GitRead,
            risk: RiskLevel::Low,
            parameters: json!({
                "type": "object",
                "properties": { "repo_path": { "type": "string", "description": "Defaults to the first workspace root" } }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let GitRepoArgs { repo_path } = parse_args(args)?;
        run_git(ctx, repo_path, &["status", "--short", "--branch"]).await
    }
}

pub struct GitDiffTool;

#[derive(Deserialize)]
struct GitDiffArgs {
    #[serde(default)]
    repo_path: Option<String>,
    #[serde(default)]
    staged: bool,
}

#[async_trait]
impl Tool for GitDiffTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git.diff".to_string(),
            description: "Show git diff (optionally staged) for a workspace repository."
                .to_string(),
            category: ToolCategory::GitRead,
            risk: RiskLevel::Low,
            parameters: json!({
                "type": "object",
                "properties": {
                    "repo_path": { "type": "string" },
                    "staged": { "type": "boolean" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let GitDiffArgs { repo_path, staged } = parse_args(args)?;
        let mut git_args = vec!["diff"];
        if staged {
            git_args.push("--staged");
        }
        run_git(ctx, repo_path, &git_args).await
    }
}

pub struct GitCommitTool;

#[derive(Deserialize)]
struct GitCommitArgs {
    message: String,
    #[serde(default)]
    repo_path: Option<String>,
}

#[async_trait]
impl Tool for GitCommitTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git.commit".to_string(),
            description: "Commit staged changes in a workspace repository.".to_string(),
            category: ToolCategory::GitWrite,
            risk: RiskLevel::High,
            parameters: json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" },
                    "repo_path": { "type": "string" }
                },
                "required": ["message"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let GitCommitArgs { message, repo_path } = parse_args(args)?;
        if message.trim().is_empty() {
            return Err(ToolError::InvalidArguments(
                "commit message must not be empty".to_string(),
            ));
        }
        run_git(ctx, repo_path, &["commit", "-m", &message]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iris_common::{IrisConfig, PermissionConfig, WorkspaceConfig};

    fn test_ctx() -> (ToolContext, PathBuf) {
        let root = std::env::temp_dir().join(format!("iris_tools_{}", iris_common::new_id("t")));
        std::fs::create_dir_all(&root).unwrap();
        let cfg = IrisConfig {
            workspace: WorkspaceConfig {
                roots: vec![root.to_string_lossy().to_string()],
            },
            permissions: PermissionConfig::default(),
            ..Default::default()
        };
        let permissions = PermissionManager::from_config(&cfg).unwrap();
        (
            ToolContext {
                permissions,
                browser: BrowserConfig::default(),
                desktop: DesktopConfig::default(),
                data_dir: root.clone(),
            },
            root,
        )
    }

    #[tokio::test]
    async fn write_read_list_and_search_inside_workspace() {
        let (ctx, root) = test_ctx();
        let registry = ToolRegistry::builtin();
        registry
            .execute(
                "fs.write_file",
                &ctx,
                &json!({ "path": "notes/todo.txt", "content": "hello iris\nsecond line" }),
            )
            .await
            .unwrap();
        let read = registry
            .execute("fs.read_file", &ctx, &json!({ "path": "notes/todo.txt" }))
            .await
            .unwrap();
        assert!(read["content"].as_str().unwrap().contains("hello iris"));
        let listed = registry
            .execute("fs.list_dir", &ctx, &json!({ "path": "notes" }))
            .await
            .unwrap();
        assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
        let found = registry
            .execute("fs.search", &ctx, &json!({ "query": "iris" }))
            .await
            .unwrap();
        assert_eq!(found["matches"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn filesystem_tools_enforce_workspace_bounds() {
        let (ctx, root) = test_ctx();
        let registry = ToolRegistry::builtin();
        let err = registry
            .execute(
                "fs.write_file",
                &ctx,
                &json!({ "path": "../escape.txt", "content": "nope" }),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::Access(_)));
        let outside = std::env::temp_dir().join("iris_tools_outside.txt");
        let err = registry
            .execute(
                "fs.read_file",
                &ctx,
                &json!({ "path": outside.to_string_lossy() }),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::Access(_)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn powershell_runs_with_timeout() {
        let (ctx, root) = test_ctx();
        let registry = ToolRegistry::builtin();
        let out = registry
            .execute(
                "terminal.run_powershell",
                &ctx,
                &json!({ "command": "Write-Output 'iris-ok'", "timeout_ms": 15000 }),
            )
            .await
            .unwrap();
        assert_eq!(out["exit_code"].as_i64(), Some(0));
        assert!(out["stdout"].as_str().unwrap().contains("iris-ok"));
        let _ = std::fs::remove_dir_all(root);
    }
}
