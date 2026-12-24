//! Provider and agent adapters for Iris.
//!
//! Iris only integrates through officially supported paths: local echo,
//! external agent CLIs (OpenCode, Codex CLI), and official HTTP APIs
//! (OpenAI-compatible, Google Gemini). Web-session cookies/tokens of free web
//! accounts are never extracted or reused here.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use iris_common::{ProviderDescriptor, ProvidersConfig};
use iris_platform::{CredentialStore, provider_api_key_entry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

const CLI_TIMEOUT: Duration = Duration::from_secs(180);
const HTTP_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub conversation_id: String,
    pub messages: Vec<ChatMessage>,
    pub model: Option<String>,
    pub system_prompt: Option<String>,
    pub workspace: Option<PathBuf>,
    /// Every workspace root allowed by Iris permission policy. External agent
    /// runtimes use this list to choose their working directory.
    #[serde(default)]
    pub workspace_roots: Vec<PathBuf>,
}

/// Choose the working directory for an external CLI runtime. Prefer an allowed
/// root explicitly mentioned in the conversation (newest message first), then
/// fall back to the primary workspace.
fn external_workspace(request: &ProviderRequest) -> Option<PathBuf> {
    let roots: Vec<&PathBuf> = if request.workspace_roots.is_empty() {
        request.workspace.iter().collect()
    } else {
        request.workspace_roots.iter().collect()
    };
    for message in request.messages.iter().rev() {
        let content = message.content.to_lowercase();
        for root in &roots {
            let text = root.to_string_lossy();
            let needle = text.trim_end_matches(['\\', '/']);
            if !needle.is_empty() && content.contains(&needle.to_lowercase()) {
                return Some((*root).clone());
            }
        }
    }
    request
        .workspace
        .clone()
        .or_else(|| roots.first().map(|root| (*root).clone()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderResponse {
    pub provider: String,
    pub model: Option<String>,
    pub content: String,
    /// Normalized usage JSON: `prompt_tokens`, `completion_tokens`,
    /// `total_tokens`, and `provider_raw` when the provider reported usage.
    pub usage: Option<Value>,
}

/// Normalized provider error categories shared by UI, MCP, and tests.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("provider belum tersedia: {0}")]
    Unavailable(String),
    #[error("konfigurasi provider tidak lengkap: {0}")]
    Config(String),
    #[error("autentikasi provider ditolak: {0}")]
    Auth(String),
    #[error("provider membatasi laju/kuota: {0}")]
    RateLimited(String),
    #[error("kuota provider tidak mencukupi: {0}")]
    QuotaExceeded(String),
    #[error("model atau endpoint provider tidak ditemukan: {0}")]
    NotFound(String),
    #[error("jaringan error: {0}")]
    Network(String),
    #[error("provider request timed out")]
    Timeout,
    #[error("provider command failed: {0}")]
    Command(String),
    #[error("provider HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("respons provider tidak valid: {0}")]
    InvalidResponse(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl ProviderError {
    /// Stable machine-readable category used in logs and documentation.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "unavailable",
            Self::Config(_) => "config",
            Self::Auth(_) => "auth",
            Self::RateLimited(_) => "rate_limited",
            Self::QuotaExceeded(_) => "quota_exceeded",
            Self::NotFound(_) => "not_found",
            Self::Network(_) => "network",
            Self::Timeout => "timeout",
            Self::Command(_) => "command",
            Self::Http { .. } => "http",
            Self::InvalidResponse(_) => "invalid_response",
            Self::Io(_) => "io",
        }
    }

    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Timeout | Self::Network(_) | Self::RateLimited(_) => true,
            Self::Http { status, .. } => *status >= 500 || *status == 429,
            _ => false,
        }
    }
}

#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    fn descriptor(&self) -> ProviderDescriptor;
    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError>;
}

#[derive(Clone)]
pub struct ProviderRegistry {
    adapters: HashMap<String, Arc<dyn ProviderAdapter>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
        }
    }

    pub fn register(&mut self, adapter: Arc<dyn ProviderAdapter>) {
        self.adapters.insert(adapter.descriptor().id, adapter);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn ProviderAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn descriptors(&self) -> Vec<ProviderDescriptor> {
        let mut list: Vec<_> = self.adapters.values().map(|a| a.descriptor()).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    /// Build the default registry from configuration without credential
    /// manager access (environment variables only).
    pub fn from_config(config: &ProvidersConfig) -> Self {
        Self::from_config_with_credentials(config, None)
    }

    /// Build the default registry from configuration with an optional
    /// credential store used as fallback for API keys.
    pub fn from_config_with_credentials(
        config: &ProvidersConfig,
        credentials: Option<Arc<dyn CredentialStore>>,
    ) -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(EchoProvider));
        registry.register(Arc::new(OpenCodeProvider::new(
            config.opencode_command.clone(),
        )));
        registry.register(Arc::new(CodexProvider::new(config.codex_command.clone())));
        registry.register(Arc::new(OpenAiCompatibleProvider::new(
            config.openai_base_url.clone(),
            config.openai_model.clone(),
            config.openai_api_key_env.clone(),
            credentials.clone(),
        )));
        registry.register(Arc::new(GeminiProvider::new(
            config.gemini_base_url.clone(),
            config.gemini_model.clone(),
            config.gemini_api_key_env.clone(),
            credentials,
        )));
        registry
    }
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

struct ResolvedKey {
    key: Option<String>,
    source: &'static str,
}

fn resolve_api_key(
    provider_id: &str,
    env_var: &str,
    credentials: Option<&Arc<dyn CredentialStore>>,
) -> ResolvedKey {
    if let Ok(value) = std::env::var(env_var)
        && !value.trim().is_empty()
    {
        return ResolvedKey {
            key: Some(value.trim().to_string()),
            source: "env",
        };
    }
    if let Some(store) = credentials
        && let Ok(Some(value)) = store.get(&provider_api_key_entry(provider_id))
        && !value.trim().is_empty()
    {
        return ResolvedKey {
            key: Some(value.trim().to_string()),
            source: "credential_manager",
        };
    }
    ResolvedKey {
        key: None,
        source: "missing",
    }
}

fn normalize_usage(
    prompt_tokens: Option<i64>,
    completion_tokens: Option<i64>,
    total_tokens: Option<i64>,
    provider_raw: Value,
) -> Value {
    let total = total_tokens.or_else(|| match (prompt_tokens, completion_tokens) {
        (Some(p), Some(c)) => Some(p + c),
        _ => None,
    });
    json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": total,
        "provider_raw": provider_raw,
    })
}

fn usage_from_openai(usage: Option<&Value>) -> Option<Value> {
    let raw = usage?;
    Some(normalize_usage(
        raw.get("prompt_tokens").and_then(Value::as_i64),
        raw.get("completion_tokens").and_then(Value::as_i64),
        raw.get("total_tokens").and_then(Value::as_i64),
        raw.clone(),
    ))
}

fn http_error(status: u16, body: &str) -> ProviderError {
    let message = extract_error_message(body);
    let lower = message.to_lowercase();
    let quota_hint = lower.contains("quota")
        || lower.contains("billing")
        || lower.contains("insufficient")
        || lower.contains("exceeded your current");
    if status == 429 || (status == 403 && quota_hint) || status == 402 {
        if quota_hint || status == 402 {
            return ProviderError::QuotaExceeded(format!("HTTP {status}: {message}"));
        }
        return ProviderError::RateLimited(format!("HTTP {status}: {message}"));
    }
    if status == 401 || status == 403 {
        return ProviderError::Auth(format!("HTTP {status}: {message}"));
    }
    if status == 404 {
        return ProviderError::NotFound(format!("HTTP {status}: {message}"));
    }
    ProviderError::Http { status, message }
}

fn extract_error_message(body: &str) -> String {
    let parsed = serde_json::from_str::<Value>(body).ok();
    if let Some(value) = parsed.as_ref() {
        for pointer in ["/error/message", "/error/status", "/message", "/detail"] {
            if let Some(text) = value.pointer(pointer).and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                return truncate(text.trim(), 500);
            }
        }
    }
    truncate(body.trim(), 500)
}

fn map_reqwest_error(err: reqwest::Error) -> ProviderError {
    if err.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::Network(err.to_string())
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(max).collect();
        format!("{truncated}...")
    }
}

/// How a resolved CLI program must be launched on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliKind {
    /// Native executable (`.exe`/`.com` or PE binary) launched directly.
    Direct,
    /// Batch shim (`.cmd`/`.bat`) launched through `cmd.exe`.
    CmdScript,
    /// PowerShell script (`.ps1`) launched through `powershell.exe`.
    PowerShellScript,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedCli {
    path: PathBuf,
    kind: CliKind,
}

fn is_pe_executable(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic).is_ok() && &magic == b"MZ"
}

fn classify_executable(path: &Path) -> Option<CliKind> {
    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "cmd" | "bat" if cfg!(windows) => Some(CliKind::CmdScript),
        "ps1" if cfg!(windows) => Some(CliKind::PowerShellScript),
        "exe" | "com" if cfg!(windows) => is_pe_executable(path).then_some(CliKind::Direct),
        // Extensionless (or unknown-extension) files are only accepted when they
        // are real Windows PE binaries; POSIX shell shims created by npm/pnpm
        // must never be passed to CreateProcess (it fails with os error 193).
        _ if cfg!(windows) => is_pe_executable(path).then_some(CliKind::Direct),
        _ => None,
    }
}

#[cfg(windows)]
fn parse_pathext(pathext: Option<&OsStr>) -> Vec<String> {
    const DEFAULT_EXTENSIONS: &[&str] = &[".exe", ".com", ".bat", ".cmd"];
    let raw = pathext.and_then(OsStr::to_str).unwrap_or_default();
    let mut exts: Vec<String> = Vec::new();
    for part in raw.split(';') {
        let ext = part.trim().to_ascii_lowercase();
        if ext.is_empty() || !ext.starts_with('.') {
            continue;
        }
        let known = matches!(ext.as_str(), ".exe" | ".com" | ".cmd" | ".bat" | ".ps1");
        if known && !exts.contains(&ext) {
            exts.push(ext);
        }
    }
    if exts.is_empty() {
        exts = DEFAULT_EXTENSIONS
            .iter()
            .map(|ext| ext.to_string())
            .collect();
    }
    // Prefer native binaries over command scripts when both exist in the same
    // directory (stable sort keeps PATHEXT order inside each group).
    exts.sort_by_key(|ext| match ext.as_str() {
        ".exe" | ".com" => 0,
        ".cmd" | ".bat" => 1,
        _ => 2,
    });
    exts
}

#[cfg(windows)]
fn resolve_in_dirs(command: &str, dirs: &[PathBuf], exts: &[String]) -> Option<ResolvedCli> {
    let direct = Path::new(command);
    let has_known_ext = direct
        .extension()
        .and_then(OsStr::to_str)
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "exe" | "com" | "bat" | "cmd" | "ps1"
            )
        })
        .unwrap_or(false);
    for dir in dirs {
        if dir.as_os_str().is_empty() {
            continue;
        }
        if has_known_ext {
            let candidate = dir.join(command);
            if let Some(kind) = classify_executable(&candidate) {
                return Some(ResolvedCli {
                    path: candidate,
                    kind,
                });
            }
            continue;
        }
        for ext in exts {
            let candidate = dir.join(format!("{command}{ext}"));
            if let Some(kind) = classify_executable(&candidate) {
                return Some(ResolvedCli {
                    path: candidate,
                    kind,
                });
            }
        }
    }
    None
}

#[cfg(windows)]
fn resolve_in_windows_path(
    command: &str,
    path_var: &OsStr,
    pathext: Option<&OsStr>,
) -> Option<ResolvedCli> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    let exts = parse_pathext(pathext);
    resolve_in_dirs(command, &dirs, &exts)
}

/// Resolve a CLI name or path without spawning any subprocess. On Windows this
/// walks PATH and PATHEXT looking for real executables (`.exe`/`.com`) or
/// command shims (`.cmd`/`.bat`), skipping extensionless POSIX shims that npm
/// and pnpm place next to the `.cmd` wrapper.
fn resolve_cli(command: &str) -> Option<ResolvedCli> {
    let trimmed = command.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    let looks_like_path = direct.is_absolute()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || direct.components().count() > 1;
    if looks_like_path {
        return classify_executable(direct).map(|kind| ResolvedCli {
            path: direct.to_path_buf(),
            kind,
        });
    }
    #[cfg(windows)]
    {
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        let pathext = std::env::var_os("PATHEXT");
        resolve_in_windows_path(trimmed, &path_var, pathext.as_deref())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(trimmed);
            let is_executable = std::fs::metadata(&candidate)
                .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
                .unwrap_or(false);
            if is_executable {
                return Some(ResolvedCli {
                    path: candidate,
                    kind: CliKind::Direct,
                });
            }
        }
        None
    }
}

/// Quote one argument for a `cmd.exe /C` command line. Callers only pass fixed,
/// non-interactive subcommand tokens (prompts travel over stdin), but keep this
/// safe for future flags that contain spaces or shell metacharacters.
fn quote_cmd_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg.chars().any(|c| {
            c.is_whitespace()
                || matches!(c, '"' | '&' | '|' | '<' | '>' | '(' | ')' | '^' | '%' | '!')
        });
    if !needs_quotes {
        arg.to_string()
    } else {
        format!("\"{}\"", arg.replace('"', "\\\""))
    }
}

/// Build the full command line passed to `cmd.exe /D /S /C` for `.cmd`/`.bat`
/// shims. The outer quote pair is the documented `/S /C` convention so the
/// quoted program path (which may contain spaces) is preserved.
fn build_cmd_script_command_line(program: &Path, args: &[&str]) -> String {
    let mut line = String::from("\"\"");
    line.push_str(&program.to_string_lossy());
    line.push('"');
    for arg in args {
        line.push(' ');
        line.push_str(&quote_cmd_arg(arg));
    }
    line.push('"');
    line
}

fn apply_no_window(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn cli_command(resolved: &ResolvedCli, args: &[&str]) -> tokio::process::Command {
    let mut cmd = match resolved.kind {
        CliKind::CmdScript => {
            let mut cmd = tokio::process::Command::new("cmd.exe");
            cmd.arg("/D").arg("/S").arg("/C");
            #[cfg(windows)]
            cmd.raw_arg(build_cmd_script_command_line(&resolved.path, args));
            #[cfg(not(windows))]
            cmd.args(args);
            cmd
        }
        CliKind::PowerShellScript => {
            let mut cmd = tokio::process::Command::new("powershell.exe");
            cmd.arg("-NoProfile")
                .arg("-NonInteractive")
                .arg("-ExecutionPolicy")
                .arg("Bypass")
                .arg("-File")
                .arg(&resolved.path)
                .args(args);
            cmd
        }
        CliKind::Direct => {
            let mut cmd = tokio::process::Command::new(&resolved.path);
            cmd.args(args);
            cmd
        }
    };
    apply_no_window(&mut cmd);
    cmd
}

fn build_cli_prompt(request: &ProviderRequest, intro: &str) -> String {
    let mut prompt = String::new();
    if let Some(system) = &request.system_prompt {
        prompt.push_str(system);
        prompt.push_str("\n\n");
    }
    prompt.push_str(intro);
    prompt.push('\n');
    for msg in &request.messages {
        prompt.push_str(&format!("[{}] {}\n", msg.role, msg.content));
    }
    prompt.push_str("\nLanjutkan percakapan di atas sebagai assistant.");
    prompt
}

// ---------------------------------------------------------------------------
// Local echo provider (works offline, useful to test the full harness loop)
// ---------------------------------------------------------------------------

pub struct EchoProvider;

#[async_trait]
impl ProviderAdapter for EchoProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            id: "iris-echo".to_string(),
            name: "Iris Echo (local)".to_string(),
            kind: "local".to_string(),
            status: "ready".to_string(),
            capabilities: vec!["chat".to_string()],
            description:
                "Provider lokal untuk menguji alur chat dan context handoff tanpa akun eksternal."
                    .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("(tidak ada pesan pengguna)");
        let content = format!(
            "[Iris Echo] Saya menerima {} pesan dalam konteks ini. Pesan terakhir Anda: \"{}\"",
            request.messages.len(),
            last_user
        );
        Ok(ProviderResponse {
            provider: "iris-echo".to_string(),
            model: Some("echo".to_string()),
            content,
            usage: None,
        })
    }
}

// ---------------------------------------------------------------------------
// OpenCode external runtime adapter
// ---------------------------------------------------------------------------

pub struct OpenCodeProvider {
    command: String,
    resolved: Option<ResolvedCli>,
}

impl OpenCodeProvider {
    pub fn new(command: String) -> Self {
        let resolved = resolve_cli(&command);
        Self { command, resolved }
    }

    fn resolved(&self) -> Option<&ResolvedCli> {
        self.resolved.as_ref()
    }
}

#[async_trait]
impl ProviderAdapter for OpenCodeProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let available = self.resolved().is_some();
        ProviderDescriptor {
            id: "opencode".to_string(),
            name: "OpenCode".to_string(),
            kind: "external-agent-runtime".to_string(),
            status: if available {
                "ready".to_string()
            } else {
                "not_installed".to_string()
            },
            capabilities: vec!["chat".to_string(), "agent-runtime".to_string()],
            description:
                "Runtime coding agent eksternal; dipanggil lewat CLI non-interaktif `opencode run`."
                    .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let program = self.resolved().cloned().ok_or_else(|| {
            ProviderError::Unavailable(format!(
                "perintah '{}' tidak ditemukan atau bukan executable Windows yang valid. Pasang OpenCode atau atur providers.opencode_command.",
                self.command
            ))
        })?;
        let prompt = build_cli_prompt(&request, "Riwayat percakapan (dari Iris):");
        // Prompt dikirim lewat stdin (bukan argumen command line) agar aman untuk
        // prompt multi-baris, karakter shell, dan batas panjang command line Windows.
        let mut cmd = cli_command(&program, &["run"]);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(ws) = external_workspace(&request) {
            cmd.current_dir(ws);
        }
        let mut child = cmd.spawn().map_err(ProviderError::Io)?;
        let mut stdin = child.stdin.take().ok_or_else(|| {
            ProviderError::Command("gagal membuka stdin untuk opencode run".to_string())
        })?;
        let output = tokio::time::timeout(CLI_TIMEOUT, async move {
            stdin.write_all(prompt.as_bytes()).await?;
            stdin.shutdown().await?;
            drop(stdin);
            child.wait_with_output().await
        })
        .await
        .map_err(|_| ProviderError::Timeout)?
        .map_err(ProviderError::Io)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Command(format!(
                "opencode run gagal ({}): {}",
                output.status,
                truncate(stderr.trim(), 800)
            )));
        }
        let content = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if content.is_empty() {
            return Err(ProviderError::Command(
                "opencode run selesai tanpa output".to_string(),
            ));
        }
        Ok(ProviderResponse {
            provider: "opencode".to_string(),
            model: None,
            content,
            usage: None,
        })
    }
}

// ---------------------------------------------------------------------------
// Codex CLI external runtime adapter (official `codex exec` non-interactive)
// ---------------------------------------------------------------------------

pub struct CodexProvider {
    command: String,
    resolved: Option<ResolvedCli>,
}

impl CodexProvider {
    pub fn new(command: String) -> Self {
        let resolved = resolve_cli(&command);
        Self { command, resolved }
    }

    fn resolved(&self) -> Option<&ResolvedCli> {
        self.resolved.as_ref()
    }
}

#[derive(Debug, Default)]
struct CodexParsed {
    content: String,
    usage: Option<Value>,
    error: Option<String>,
    saw_json_event: bool,
}

fn parse_codex_jsonl(stdout: &str) -> std::result::Result<CodexParsed, String> {
    let mut parsed = CodexParsed::default();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        parsed.saw_json_event = true;
        match event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "item.completed" => {
                let item = &event["item"];
                if item.get("type").and_then(Value::as_str) == Some("agent_message")
                    && let Some(text) = item.get("text").and_then(Value::as_str)
                {
                    parsed.content = text.to_string();
                }
            }
            "turn.completed" => {
                if let Some(usage) = event.get("usage") {
                    let input = usage.get("input_tokens").and_then(Value::as_i64);
                    let output = usage.get("output_tokens").and_then(Value::as_i64);
                    parsed.usage = Some(normalize_usage(input, output, None, usage.clone()));
                }
            }
            "turn.failed" => {
                let message = event
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| event.get("message").and_then(Value::as_str))
                    .unwrap_or("Codex turn failed");
                parsed.error = Some(message.to_string());
            }
            "error" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| event.pointer("/error/message").and_then(Value::as_str))
                    .unwrap_or("Codex error");
                parsed.error = Some(message.to_string());
            }
            _ => {}
        }
    }
    if !parsed.saw_json_event {
        let plain = stdout.trim();
        if plain.is_empty() {
            return Err("codex exec selesai tanpa output".to_string());
        }
        parsed.content = plain.to_string();
        return Ok(parsed);
    }
    if parsed.content.trim().is_empty() {
        if let Some(err) = &parsed.error {
            return Err(err.clone());
        }
        if parsed.usage.is_some() {
            return Ok(parsed);
        }
        return Err("codex exec selesai tanpa agent_message".to_string());
    }
    Ok(parsed)
}

#[async_trait]
impl ProviderAdapter for CodexProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let available = self.resolved().is_some();
        ProviderDescriptor {
            id: "codex".to_string(),
            name: "Codex CLI".to_string(),
            kind: "external-agent-runtime".to_string(),
            status: if available {
                "ready".to_string()
            } else {
                "not_installed".to_string()
            },
            capabilities: vec![
                "chat".to_string(),
                "agent-runtime".to_string(),
                "usage".to_string(),
            ],
            description: "OpenAI Codex CLI mode non-interaktif (`codex exec --json`, sandbox read-only). Memakai autentikasi CLI yang tersimpan atau CODEX_API_KEY."
                .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let program = self.resolved().cloned().ok_or_else(|| {
            ProviderError::Unavailable(format!(
                "perintah '{}' tidak ditemukan atau bukan executable Windows yang valid. Pasang Codex CLI atau atur providers.codex_command.",
                self.command
            ))
        })?;
        let prompt = build_cli_prompt(&request, "Riwayat percakapan (dari Iris):");
        let mut cmd = cli_command(
            &program,
            &[
                "exec",
                "--json",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "-",
            ],
        );
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(ws) = external_workspace(&request) {
            cmd.current_dir(ws);
        }
        let mut child = cmd.spawn().map_err(ProviderError::Io)?;
        let mut stdin = child.stdin.take().ok_or_else(|| {
            ProviderError::Command("gagal membuka stdin untuk codex exec".to_string())
        })?;
        let output = tokio::time::timeout(CLI_TIMEOUT, async move {
            stdin.write_all(prompt.as_bytes()).await?;
            stdin.shutdown().await?;
            drop(stdin);
            child.wait_with_output().await
        })
        .await
        .map_err(|_| ProviderError::Timeout)?
        .map_err(ProviderError::Io)?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            let parsed = parse_codex_jsonl(&stdout).ok();
            let detail = parsed
                .and_then(|p| p.error)
                .unwrap_or_else(|| truncate(stderr.trim(), 800));
            return Err(ProviderError::Command(format!(
                "codex exec gagal ({}): {}",
                output.status, detail
            )));
        }
        let parsed = parse_codex_jsonl(&stdout).map_err(ProviderError::Command)?;
        Ok(ProviderResponse {
            provider: "codex".to_string(),
            model: None,
            content: parsed.content.trim().to_string(),
            usage: parsed.usage,
        })
    }
}

// ---------------------------------------------------------------------------
// Generic OpenAI-compatible endpoint (official API path, user supplies key)
// ---------------------------------------------------------------------------

pub struct OpenAiCompatibleProvider {
    base_url: String,
    model: String,
    api_key_env: String,
    credentials: Option<Arc<dyn CredentialStore>>,
}

impl OpenAiCompatibleProvider {
    pub fn new(
        base_url: String,
        model: String,
        api_key_env: String,
        credentials: Option<Arc<dyn CredentialStore>>,
    ) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key_env,
            credentials,
        }
    }

    fn resolve_key(&self) -> ResolvedKey {
        resolve_api_key(
            "openai-compatible",
            &self.api_key_env,
            self.credentials.as_ref(),
        )
    }
}

#[async_trait]
impl ProviderAdapter for OpenAiCompatibleProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let resolved = self.resolve_key();
        let has_key = resolved.key.is_some();
        ProviderDescriptor {
            id: "openai-compatible".to_string(),
            name: "OpenAI-compatible API".to_string(),
            kind: "http-api".to_string(),
            status: if has_key {
                "ready".to_string()
            } else {
                format!("needs_api_key:{}", self.api_key_env)
            },
            capabilities: vec!["chat".to_string(), "usage".to_string()],
            description: format!(
                "Endpoint resmi `/chat/completions`. API key dari env {} atau Windows Credential Manager (sumber saat ini: {}).",
                self.api_key_env, resolved.source
            ),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let resolved = self.resolve_key();
        let api_key = resolved.key.ok_or_else(|| {
            ProviderError::Config(format!(
                "API key belum tersedia: atur env {} atau simpan di Pengaturan > Kredensial Provider",
                self.api_key_env
            ))
        })?;
        let mut messages: Vec<ChatMessage> = Vec::new();
        if let Some(system) = &request.system_prompt {
            messages.push(ChatMessage {
                role: "system".to_string(),
                content: system.clone(),
            });
        }
        messages.extend(request.messages);
        let model = request.model.unwrap_or_else(|| self.model.clone());
        let url = format!("{}/chat/completions", self.base_url);
        let body = json!({ "model": model, "messages": messages, "stream": false });
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .map_err(map_reqwest_error)?;
        let resp = client
            .post(&url)
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(http_error(status.as_u16(), &text));
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| {
            ProviderError::InvalidResponse(format!(
                "JSON respons tidak valid: {e}: {}",
                truncate(&text, 500)
            ))
        })?;
        let content = value["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if content.is_empty() {
            return Err(ProviderError::InvalidResponse(format!(
                "respons tidak memiliki choices[0].message.content: {}",
                truncate(&value.to_string(), 500)
            )));
        }
        Ok(ProviderResponse {
            provider: "openai-compatible".to_string(),
            model: Some(model),
            content,
            usage: usage_from_openai(value.get("usage")),
        })
    }
}

// ---------------------------------------------------------------------------
// Google Gemini API adapter (official Generative Language REST API)
// ---------------------------------------------------------------------------

pub struct GeminiProvider {
    base_url: String,
    model: String,
    api_key_env: String,
    credentials: Option<Arc<dyn CredentialStore>>,
}

impl GeminiProvider {
    pub fn new(
        base_url: String,
        model: String,
        api_key_env: String,
        credentials: Option<Arc<dyn CredentialStore>>,
    ) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key_env,
            credentials,
        }
    }

    fn resolve_key(&self) -> ResolvedKey {
        resolve_api_key(
            "google-gemini",
            &self.api_key_env,
            self.credentials.as_ref(),
        )
    }
}

fn build_gemini_body(request: &ProviderRequest) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    for msg in &request.messages {
        let role = if msg.role == "assistant" {
            "model"
        } else {
            "user"
        };
        contents.push(json!({
            "role": role,
            "parts": [{ "text": msg.content }]
        }));
    }
    let mut body = json!({ "contents": contents });
    if let Some(system) = &request.system_prompt
        && !system.trim().is_empty()
    {
        body["system_instruction"] = json!({ "parts": [{ "text": system }] });
    }
    body
}

fn parse_gemini_response(value: &Value, model: &str) -> Result<ProviderResponse, ProviderError> {
    let mut text_parts: Vec<&str> = Vec::new();
    if let Some(parts) = value
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
    {
        for part in parts {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                text_parts.push(text);
            }
        }
    }
    let content = text_parts.join("");
    if content.trim().is_empty() {
        let block = value
            .pointer("/promptFeedback/blockReason")
            .and_then(Value::as_str)
            .or_else(|| {
                value
                    .pointer("/candidates/0/finishReason")
                    .and_then(Value::as_str)
            })
            .unwrap_or("(tidak ada detail)");
        return Err(ProviderError::InvalidResponse(format!(
            "Gemini tidak mengembalikan teks (alasan: {block})"
        )));
    }
    let usage = value.get("usageMetadata").map(|u| {
        normalize_usage(
            u.get("promptTokenCount").and_then(Value::as_i64),
            u.get("candidatesTokenCount").and_then(Value::as_i64),
            u.get("totalTokenCount").and_then(Value::as_i64),
            u.clone(),
        )
    });
    let resolved_model = value
        .get("modelVersion")
        .and_then(Value::as_str)
        .unwrap_or(model)
        .to_string();
    Ok(ProviderResponse {
        provider: "google-gemini".to_string(),
        model: Some(resolved_model),
        content,
        usage,
    })
}

#[async_trait]
impl ProviderAdapter for GeminiProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let resolved = self.resolve_key();
        let has_key = resolved.key.is_some();
        ProviderDescriptor {
            id: "google-gemini".to_string(),
            name: "Google Gemini API".to_string(),
            kind: "http-api".to_string(),
            status: if has_key {
                "ready".to_string()
            } else {
                format!("needs_api_key:{}", self.api_key_env)
            },
            capabilities: vec!["chat".to_string(), "usage".to_string()],
            description: format!(
                "Google AI for Developers `generateContent` resmi. API key dari env {} atau Windows Credential Manager (sumber saat ini: {}).",
                self.api_key_env, resolved.source
            ),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let resolved = self.resolve_key();
        let api_key = resolved.key.ok_or_else(|| {
            ProviderError::Config(format!(
                "API key Gemini belum tersedia: atur env {} atau simpan di Pengaturan > Kredensial Provider",
                self.api_key_env
            ))
        })?;
        let model = request
            .model
            .clone()
            .unwrap_or_else(|| self.model.clone())
            .trim()
            .trim_start_matches("models/")
            .to_string();
        if model.is_empty() {
            return Err(ProviderError::Config(
                "model Gemini tidak boleh kosong".to_string(),
            ));
        }
        let url = format!("{}/models/{}:generateContent", self.base_url, model);
        let body = build_gemini_body(&request);
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .map_err(map_reqwest_error)?;
        let resp = client
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(http_error(status.as_u16(), &text));
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| {
            ProviderError::InvalidResponse(format!(
                "JSON respons tidak valid: {e}: {}",
                truncate(&text, 500)
            ))
        })?;
        parse_gemini_response(&value, &model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iris_platform::InMemoryCredentialStore;

    fn echo_request() -> ProviderRequest {
        ProviderRequest {
            conversation_id: "conv_test".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "halo iris".to_string(),
            }],
            model: None,
            system_prompt: None,
            workspace: None,
            workspace_roots: Vec::new(),
        }
    }

    #[tokio::test]
    async fn echo_provider_returns_a_response() {
        let provider = EchoProvider;
        let resp = provider.send(echo_request()).await.unwrap();
        assert!(resp.content.contains("halo iris"));
    }

    #[test]
    fn external_workspace_prefers_root_mentioned_in_conversation() {
        let primary = PathBuf::from(r"C:\Users\demo\AppData\Roaming\Iris\workspace");
        let coding = PathBuf::from(r"C:\Coding");
        let mut request = echo_request();
        request.workspace = Some(primary.clone());
        request.workspace_roots = vec![primary.clone(), coding.clone()];
        request.messages = vec![ChatMessage {
            role: "user".to_string(),
            content: "tolong cek file di c:\\coding\\iris\\README.md".to_string(),
        }];
        assert_eq!(external_workspace(&request), Some(coding));

        request.messages[0].content = "halo tanpa path".to_string();
        assert_eq!(external_workspace(&request), Some(primary));
    }

    #[cfg(windows)]
    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "iris-providers-test {tag} {}",
            iris_common::new_id("t")
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn resolver_skips_posix_shims_and_picks_cmd_wrapper() {
        let dir = temp_test_dir("npm-shim");
        // Simulate an npm global bin directory: extensionless sh shim first,
        // then the .cmd wrapper and .ps1 shim.
        std::fs::write(dir.join("opencode"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("opencode.cmd"), "@echo off\r\necho ok\r\n").unwrap();
        std::fs::write(dir.join("opencode.ps1"), "Write-Output ok\n").unwrap();

        let dirs = vec![dir.clone()];
        let exts: Vec<String> = [".com", ".exe", ".bat", ".cmd"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let resolved = resolve_in_dirs("opencode", &dirs, &exts).unwrap();
        assert_eq!(resolved.path, dir.join("opencode.cmd"));
        assert_eq!(resolved.kind, CliKind::CmdScript);
        // Extensionless shim must never be selected directly.
        assert!(classify_executable(&dir.join("opencode")).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(windows)]
    #[test]
    fn resolver_prefers_exe_over_cmd_and_reads_pathext_order() {
        let dir = temp_test_dir("exe-over-cmd");
        std::fs::write(dir.join("opencode.cmd"), "@echo off\r\n").unwrap();
        std::fs::write(dir.join("opencode.exe"), b"MZfake-pe").unwrap();

        let dirs = vec![dir.clone()];
        // parse_pathext reorders native binaries ahead of cmd/bat shims.
        let exts = parse_pathext(Some(OsStr::new(".CMD;.EXE")));
        assert_eq!(exts, vec![".exe", ".cmd"]);
        let resolved = resolve_in_dirs("opencode", &dirs, &exts).unwrap();
        assert_eq!(resolved.path, dir.join("opencode.exe"));
        assert_eq!(resolved.kind, CliKind::Direct);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(windows)]
    #[test]
    fn resolver_accepts_explicit_cmd_path_but_rejects_extensionless_script() {
        let dir = temp_test_dir("explicit-path");
        let shim = dir.join("opencode");
        std::fs::write(&shim, "#!/bin/sh\n").unwrap();
        let cmd = dir.join("opencode.cmd");
        std::fs::write(&cmd, "@echo off\r\n").unwrap();
        assert!(resolve_cli(&shim.to_string_lossy()).is_none());
        let resolved = resolve_cli(&cmd.to_string_lossy()).unwrap();
        assert_eq!(resolved.kind, CliKind::CmdScript);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn cmd_wrapper_runs_with_quoted_path_and_stdin_prompt() {
        let dir = temp_test_dir("cmd wrapper");
        let script = dir.join("echo.cmd");
        // `more` echoes stdin verbatim to stdout.
        std::fs::write(&script, "@echo off\r\nmore\r\n").unwrap();
        let resolved = ResolvedCli {
            path: script,
            kind: CliKind::CmdScript,
        };
        let mut cmd = cli_command(&resolved, &["run"]);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"baris satu\nbaris dua\n").await.unwrap();
        stdin.shutdown().await.unwrap();
        drop(stdin);
        let output = child.wait_with_output().await.unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("baris satu"));
        assert!(stdout.contains("baris dua"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn registry_lists_builtin_providers() {
        let registry = ProviderRegistry::from_config(&ProvidersConfig::default());
        let ids: Vec<String> = registry.descriptors().into_iter().map(|d| d.id).collect();
        assert!(ids.contains(&"iris-echo".to_string()));
        assert!(ids.contains(&"opencode".to_string()));
        assert!(ids.contains(&"codex".to_string()));
        assert!(ids.contains(&"openai-compatible".to_string()));
        assert!(ids.contains(&"google-gemini".to_string()));
    }

    #[test]
    fn credential_store_makes_api_providers_ready() {
        let store = Arc::new(InMemoryCredentialStore::default());
        store
            .set(&provider_api_key_entry("openai-compatible"), "sk-test")
            .unwrap();
        store
            .set(&provider_api_key_entry("google-gemini"), "gem-test")
            .unwrap();
        let registry = ProviderRegistry::from_config_with_credentials(
            &ProvidersConfig::default(),
            Some(store),
        );
        let descriptors = registry.descriptors();
        let openai = descriptors
            .iter()
            .find(|d| d.id == "openai-compatible")
            .unwrap();
        let gemini = descriptors
            .iter()
            .find(|d| d.id == "google-gemini")
            .unwrap();
        assert_eq!(openai.status, "ready");
        assert!(openai.description.contains("credential_manager"));
        assert_eq!(gemini.status, "ready");
        assert!(gemini.description.contains("credential_manager"));
    }

    #[test]
    fn http_errors_are_normalized() {
        assert!(matches!(
            http_error(401, r#"{"error":{"message":"bad key"}}"#),
            ProviderError::Auth(_)
        ));
        assert!(matches!(
            http_error(429, r#"{"error":{"message":"rate limit"}}"#),
            ProviderError::RateLimited(_)
        ));
        assert!(matches!(
            http_error(429, r#"{"error":{"message":"quota exceeded"}}"#),
            ProviderError::QuotaExceeded(_)
        ));
        assert!(matches!(
            http_error(404, r#"{"error":{"message":"model not found"}}"#),
            ProviderError::NotFound(_)
        ));
        assert!(matches!(
            http_error(500, r#"{"error":{"message":"server error"}}"#),
            ProviderError::Http { status: 500, .. }
        ));
        assert_eq!(http_error(500, "x").kind(), "http");
        assert!(http_error(500, "x").is_retryable());
        assert!(!http_error(400, "x").is_retryable());
        assert!(ProviderError::Timeout.is_retryable());
    }

    #[test]
    fn gemini_body_maps_roles_and_system_prompt() {
        let request = ProviderRequest {
            conversation_id: "c".to_string(),
            messages: vec![
                ChatMessage {
                    role: "user".to_string(),
                    content: "halo".to_string(),
                },
                ChatMessage {
                    role: "assistant".to_string(),
                    content: "hai".to_string(),
                },
            ],
            model: None,
            system_prompt: Some("jadilah asisten".to_string()),
            workspace: None,
            workspace_roots: Vec::new(),
        };
        let body = build_gemini_body(&request);
        assert_eq!(body["contents"][0]["role"], "user");
        assert_eq!(body["contents"][1]["role"], "model");
        assert_eq!(
            body["system_instruction"]["parts"][0]["text"],
            "jadilah asisten"
        );
    }

    #[test]
    fn gemini_response_parses_text_and_usage() {
        let value = json!({
            "candidates": [{
                "content": { "parts": [
                    { "text": "berpikir...", "thought": true },
                    { "text": "Halo dari Gemini" }
                ]}
            }],
            "usageMetadata": {
                "promptTokenCount": 10,
                "candidatesTokenCount": 4,
                "totalTokenCount": 14
            },
            "modelVersion": "gemini-2.5-flash"
        });
        let parsed = parse_gemini_response(&value, "fallback").unwrap();
        assert_eq!(parsed.content, "Halo dari Gemini");
        assert_eq!(parsed.model.as_deref(), Some("gemini-2.5-flash"));
        let usage = parsed.usage.unwrap();
        assert_eq!(usage["prompt_tokens"], 10);
        assert_eq!(usage["completion_tokens"], 4);
        assert_eq!(usage["total_tokens"], 14);
    }

    #[test]
    fn gemini_response_handles_blocked_prompt() {
        let value = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
        let err = parse_gemini_response(&value, "gemini").unwrap_err();
        assert!(matches!(err, ProviderError::InvalidResponse(_)));
        assert!(err.to_string().contains("SAFETY"));
    }

    #[test]
    fn codex_jsonl_extracts_final_message_and_usage() {
        let stdout = r#"{"type":"thread.started","thread_id":"t1"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"i1","type":"agent_message","text":"Repo memiliki docs dan src."}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":20,"output_tokens":12,"reasoning_output_tokens":0}}"#;
        let parsed = parse_codex_jsonl(stdout).unwrap();
        assert_eq!(parsed.content, "Repo memiliki docs dan src.");
        let usage = parsed.usage.unwrap();
        assert_eq!(usage["prompt_tokens"], 100);
        assert_eq!(usage["completion_tokens"], 12);
        assert_eq!(usage["total_tokens"], 112);
    }

    #[test]
    fn codex_jsonl_reports_turn_failed() {
        let stdout = r#"{"type":"turn.failed","error":{"message":"not logged in"}}"#;
        let err = parse_codex_jsonl(stdout).unwrap_err();
        assert_eq!(err, "not logged in");
    }

    #[test]
    fn codex_jsonl_accepts_plain_output_fallback() {
        let parsed = parse_codex_jsonl("jawaban polos").unwrap();
        assert_eq!(parsed.content, "jawaban polos");
        assert!(parsed.usage.is_none());
    }

    async fn mock_http_server(
        response_body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut content_length = None;
            let mut header_end = None;
            loop {
                let n = socket.read(&mut tmp).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]).to_lowercase();
                    content_length = headers.lines().find_map(|line| {
                        line.strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                    });
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_length.unwrap_or(0)
                {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn gemini_adapter_posts_official_request_and_parses_usage() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"Halo dari mock Gemini"}]}}],"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":3,"totalTokenCount":10},"modelVersion":"gemini-2.5-flash"}"#;
        let (base, handle) = mock_http_server(body).await;
        let store = Arc::new(InMemoryCredentialStore::default());
        store
            .set(&provider_api_key_entry("google-gemini"), "gem-key")
            .unwrap();
        let provider = GeminiProvider::new(
            format!("{base}/v1beta"),
            "gemini-2.5-flash".to_string(),
            "IRIS_TEST_UNSET_GEMINI_ENV".to_string(),
            Some(store),
        );
        let request = ProviderRequest {
            conversation_id: "conv_mock".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "halo gemini".to_string(),
            }],
            model: None,
            system_prompt: Some("jawab singkat".to_string()),
            workspace: None,
            workspace_roots: Vec::new(),
        };
        let response = provider.send(request).await.unwrap();
        assert_eq!(response.content, "Halo dari mock Gemini");
        assert_eq!(response.usage.unwrap()["total_tokens"], 10);
        let raw_request = handle.await.unwrap();
        let lower = raw_request.to_lowercase();
        assert!(
            raw_request
                .starts_with("POST /v1beta/models/gemini-2.5-flash:generateContent HTTP/1.1")
        );
        assert!(lower.contains("x-goog-api-key: gem-key"));
        assert!(raw_request.contains("\"system_instruction\""));
        assert!(raw_request.contains("halo gemini"));
    }

    #[tokio::test]
    async fn openai_adapter_uses_bearer_key_and_credential_manager() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"Halo dari mock OpenAI"}}],"usage":{"prompt_tokens":4,"completion_tokens":2,"total_tokens":6}}"#;
        let (base, handle) = mock_http_server(body).await;
        let store = Arc::new(InMemoryCredentialStore::default());
        store
            .set(&provider_api_key_entry("openai-compatible"), "sk-mock")
            .unwrap();
        let provider = OpenAiCompatibleProvider::new(
            base,
            "test-model".to_string(),
            "IRIS_TEST_UNSET_OPENAI_ENV".to_string(),
            Some(store),
        );
        let response = provider.send(echo_request()).await.unwrap();
        assert_eq!(response.content, "Halo dari mock OpenAI");
        assert_eq!(response.usage.unwrap()["total_tokens"], 6);
        let raw_request = handle.await.unwrap();
        let lower = raw_request.to_lowercase();
        assert!(raw_request.starts_with("POST /chat/completions HTTP/1.1"));
        assert!(lower.contains("authorization: bearer sk-mock"));
        assert!(raw_request.contains("\"model\":\"test-model\""));
    }
}
