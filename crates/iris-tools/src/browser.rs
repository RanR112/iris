//! Browser automation through the Chrome DevTools Protocol on a dedicated,
//! Iris-managed browser profile. Iris never connects to the user's normal
//! browser profile or extracts cookies/session tokens.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use iris_common::{BrowserConfig, now_ms};
use iris_permissions::{RiskLevel, ToolCategory};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use url::Url;

use crate::{MAX_OUTPUT_CHARS, Tool, ToolContext, ToolDescriptor, ToolError, parse_args};

const BROWSER_TOOL_NAMES: [&str; 4] = [
    "browser.navigate",
    "browser.list_pages",
    "browser.read_text",
    "browser.screenshot",
];

pub fn register(registry: &mut crate::ToolRegistry) {
    let _ = BROWSER_TOOL_NAMES;
    registry.register(std::sync::Arc::new(NavigateTool));
    registry.register(std::sync::Arc::new(ListPagesTool));
    registry.register(std::sync::Arc::new(ReadTextTool));
    registry.register(std::sync::Arc::new(ScreenshotTool));
}

fn browser_err(message: impl Into<String>) -> ToolError {
    ToolError::Command(format!("browser: {}", message.into()))
}

pub fn domain_allowed(host: &str, rules: &[String]) -> bool {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    if host.is_empty() {
        return false;
    }
    for raw in rules {
        let rule = raw.trim().trim_end_matches('.').to_lowercase();
        if rule.is_empty() {
            continue;
        }
        if rule == "*" {
            return true;
        }
        let rule = rule
            .strip_prefix("https://")
            .or_else(|| rule.strip_prefix("http://"))
            .unwrap_or(&rule);
        // Ignore path/port suffixes pasted from a browser address bar.
        let rule = rule.split('/').next().unwrap_or(rule);
        let rule = rule.rsplit_once(':').map(|(h, _)| h).unwrap_or(rule);
        if let Some(suffix) = rule.strip_prefix("*.") {
            if !suffix.is_empty() && (host == suffix || host.ends_with(&format!(".{suffix}"))) {
                return true;
            }
        } else if host == rule {
            return true;
        }
    }
    false
}

fn navigation_url(raw: &str, cfg: &BrowserConfig) -> Result<Url, ToolError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidArguments(
            "url tidak boleh kosong".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).ok();
    let url = match parsed {
        Some(url) if matches!(url.scheme(), "http" | "https") => url,
        Some(_) => {
            // Allow common `host:port` shorthand while rejecting non-web
            // schemes such as javascript:, file:, data:, chrome:, and about:.
            let authority = trimmed.split('/').next().unwrap_or(trimmed);
            let host_port = authority.rsplit_once(':').is_some_and(|(host, port)| {
                !host.is_empty()
                    && !host.contains(':')
                    && !port.is_empty()
                    && port.chars().all(|c| c.is_ascii_digit())
            });
            if host_port {
                Url::parse(&format!("https://{trimmed}"))
                    .map_err(|e| ToolError::InvalidArguments(format!("url tidak valid: {e}")))?
            } else {
                let scheme = trimmed.split(':').next().unwrap_or("unknown");
                return Err(ToolError::Access(format!(
                    "skema URL '{scheme}' tidak diizinkan; hanya http/https"
                )));
            }
        }
        None => Url::parse(&format!("https://{trimmed}"))
            .map_err(|e| ToolError::InvalidArguments(format!("url tidak valid: {e}")))?,
    };
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(ToolError::Access(format!(
                "skema URL '{other}' tidak diizinkan; hanya http/https"
            )));
        }
    }
    let host = url
        .host_str()
        .ok_or_else(|| ToolError::InvalidArguments("URL tidak memiliki host".to_string()))?;
    if !domain_allowed(host, &cfg.allowed_domains) {
        return Err(ToolError::Access(format!(
            "domain '{host}' tidak ada di browser.allowed_domains"
        )));
    }
    Ok(url)
}

fn current_url_allowed(raw: &str, cfg: &BrowserConfig) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "about:blank" {
        return true;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return false;
    };
    match url.scheme() {
        "http" | "https" => url
            .host_str()
            .map(|host| domain_allowed(host, &cfg.allowed_domains))
            .unwrap_or(false),
        _ => false,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BrowserMarker {
    pid: u32,
    port: u16,
    executable: String,
}

fn browser_dir(ctx: &ToolContext) -> PathBuf {
    ctx.data_dir.join("browser")
}

fn marker_path(ctx: &ToolContext) -> PathBuf {
    browser_dir(ctx).join("managed.json")
}

fn read_marker(ctx: &ToolContext) -> Option<BrowserMarker> {
    let raw = std::fs::read_to_string(marker_path(ctx)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn http_client(timeout_ms: u64) -> Result<reqwest::Client, ToolError> {
    reqwest::Client::builder()
        .timeout(Duration::from_millis(timeout_ms.max(500)))
        .no_proxy()
        .build()
        .map_err(|e| browser_err(format!("gagal membuat HTTP client: {e}")))
}

fn cdp_base(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

async fn endpoint_ready(client: &reqwest::Client, port: u16) -> bool {
    match client
        .get(format!("{}/json/version", cdp_base(port)))
        .send()
        .await
    {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

fn locate_browser(configured: &str) -> Result<PathBuf, ToolError> {
    if !configured.trim().is_empty() {
        let path = PathBuf::from(configured.trim());
        if path.is_file() {
            return Ok(path);
        }
        return Err(ToolError::InvalidArguments(format!(
            "browser.executable tidak ditemukan: {}",
            path.display()
        )));
    }
    let mut candidates = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            let base = PathBuf::from(base);
            candidates.push(
                base.join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
            );
            candidates.push(
                base.join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            );
        }
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            ToolError::Command(
                "tidak menemukan Microsoft Edge atau Google Chrome; atur browser.executable di Pengaturan"
                    .to_string(),
            )
        })
}

async fn managed_endpoint(ctx: &ToolContext) -> Result<Option<(reqwest::Client, u16)>, ToolError> {
    let port = ctx.browser.cdp_port;
    if port == 0 {
        return Err(ToolError::InvalidArguments(
            "browser.cdp_port harus 1-65535".to_string(),
        ));
    }
    let probe = http_client(1_500)?;
    if !endpoint_ready(&probe, port).await {
        return Ok(None);
    }
    // Refuse to attach to an unknown debugging endpoint on this port.
    match read_marker(ctx) {
        Some(marker) if marker.port == port && crate::winutil::process_alive(marker.pid) => {}
        _ => {
            return Err(ToolError::Access(format!(
                "port CDP {port} sedang dipakai proses lain. Iris tidak akan terhubung ke browser di luar profil terkelola; pilih port lain di Pengaturan."
            )));
        }
    }
    let timeout = ctx.browser.timeout_ms.clamp(2_000, 120_000);
    Ok(Some((http_client(timeout)?, port)))
}

async fn ensure_browser(ctx: &ToolContext) -> Result<(reqwest::Client, u16), ToolError> {
    if let Some(endpoint) = managed_endpoint(ctx).await? {
        return Ok(endpoint);
    }
    let executable = locate_browser(&ctx.browser.executable)?;
    let port = ctx.browser.cdp_port;
    let dir = browser_dir(ctx);
    let profile = dir.join("profile");
    std::fs::create_dir_all(&profile)?;

    let mut command = std::process::Command::new(&executable);
    command
        .arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-default-apps",
            "--disable-features=Translate,MediaRouter,OptimizationHints",
            "--window-size=1366,900",
        ])
        .arg("about:blank")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if ctx.browser.headless {
        command.args(["--headless=new", "--disable-gpu", "--hide-scrollbars"]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| browser_err(format!("gagal menjalankan {}: {e}", executable.display())))?;
    let marker = BrowserMarker {
        pid: child.id(),
        port,
        executable: executable.display().to_string(),
    };
    std::fs::write(
        marker_path(ctx),
        serde_json::to_string_pretty(&marker).unwrap_or_default(),
    )?;

    let timeout = ctx.browser.timeout_ms.clamp(2_000, 120_000);
    let probe = http_client(1_500)?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout);
    while tokio::time::Instant::now() < deadline {
        if endpoint_ready(&probe, port).await {
            return Ok((http_client(timeout)?, port));
        }
        if let Ok(Some(status)) = child.try_wait() {
            let _ = std::fs::remove_file(marker_path(ctx));
            return Err(browser_err(format!(
                "browser berhenti sebelum CDP siap (exit {status}); periksa browser.executable"
            )));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let _ = child.kill();
    let _ = std::fs::remove_file(marker_path(ctx));
    Err(ToolError::Timeout)
}

#[derive(Debug, Clone, Deserialize)]
struct CdpTarget {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    url: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    ws_url: Option<String>,
}

async fn list_targets(client: &reqwest::Client, port: u16) -> Result<Vec<CdpTarget>, ToolError> {
    let resp = client
        .get(format!("{}/json/list", cdp_base(port)))
        .send()
        .await
        .map_err(|e| browser_err(format!("gagal membaca target CDP: {e}")))?;
    if !resp.status().is_success() {
        return Err(browser_err(format!(
            "CDP /json/list mengembalikan HTTP {}",
            resp.status()
        )));
    }
    resp.json::<Vec<CdpTarget>>()
        .await
        .map_err(|e| browser_err(format!("respons target CDP tidak valid: {e}")))
}

async fn ensure_page(client: &reqwest::Client, port: u16) -> Result<CdpTarget, ToolError> {
    let targets = list_targets(client, port).await?;
    if let Some(page) = targets
        .iter()
        .find(|t| t.kind == "page" && t.ws_url.is_some())
    {
        return Ok(page.clone());
    }
    let url = format!("{}/json/new?about:blank", cdp_base(port));
    let mut resp = client
        .put(&url)
        .send()
        .await
        .map_err(|e| browser_err(format!("gagal membuat tab: {e}")))?;
    if !resp.status().is_success() {
        resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| browser_err(format!("gagal membuat tab: {e}")))?;
    }
    if !resp.status().is_success() {
        return Err(browser_err(format!(
            "gagal membuat tab (HTTP {})",
            resp.status()
        )));
    }
    let target: CdpTarget = resp
        .json()
        .await
        .map_err(|e| browser_err(format!("respons tab tidak valid: {e}")))?;
    if target.ws_url.is_none() {
        return Err(browser_err("tab baru tidak memiliki webSocketDebuggerUrl"));
    }
    Ok(target)
}

struct CdpClient {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    timeout: Duration,
}

impl CdpClient {
    async fn connect(url: &str, timeout: Duration) -> Result<Self, ToolError> {
        let (ws, _) = tokio::time::timeout(timeout, tokio_tungstenite::connect_async(url))
            .await
            .map_err(|_| ToolError::Timeout)?
            .map_err(|e| browser_err(format!("gagal terhubung ke CDP: {e}")))?;
        Ok(Self {
            ws,
            next_id: 0,
            timeout,
        })
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, ToolError> {
        self.next_id += 1;
        let id = self.next_id;
        let payload = json!({ "id": id, "method": method, "params": params }).to_string();
        self.ws
            .send(Message::Text(payload.into()))
            .await
            .map_err(|e| browser_err(format!("gagal mengirim {method}: {e}")))?;
        loop {
            let next = tokio::time::timeout(self.timeout, self.ws.next())
                .await
                .map_err(|_| ToolError::Timeout)?;
            match next {
                Some(Ok(Message::Text(text))) => {
                    let value: Value = serde_json::from_str(text.as_str())
                        .map_err(|e| browser_err(format!("JSON CDP tidak valid: {e}")))?;
                    if value.get("id").and_then(Value::as_u64) == Some(id) {
                        if let Some(error) = value.get("error") {
                            let message = error
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("unknown CDP error");
                            return Err(browser_err(format!("{method}: {message}")));
                        }
                        return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    let _ = self.ws.send(Message::Pong(payload)).await;
                }
                Some(Ok(Message::Close(_))) | None => {
                    return Err(browser_err("koneksi CDP ditutup"));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(browser_err(format!("error CDP: {e}"))),
            }
        }
    }

    async fn evaluate(&mut self, expression: &str) -> Result<Value, ToolError> {
        let response = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true
                }),
            )
            .await?;
        if let Some(exception) = response.get("exceptionDetails") {
            let text = exception
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("JavaScript exception");
            return Err(browser_err(format!("evaluate gagal: {text}")));
        }
        Ok(response
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PageInfo {
    title: String,
    url: String,
}

async fn page_info(client: &mut CdpClient) -> Result<PageInfo, ToolError> {
    let value = client
        .evaluate("JSON.stringify({title: document.title, url: location.href})")
        .await?;
    let raw = value
        .as_str()
        .ok_or_else(|| browser_err("gagal membaca info halaman"))?;
    serde_json::from_str(raw).map_err(|e| browser_err(format!("info halaman tidak valid: {e}")))
}

async fn wait_loaded(client: &mut CdpClient) -> Result<(), ToolError> {
    let deadline = tokio::time::Instant::now() + client.timeout;
    loop {
        match client.evaluate("document.readyState").await {
            Ok(Value::String(state)) if state == "complete" => return Ok(()),
            Ok(_) | Err(ToolError::Command(_)) => {}
            Err(other) => return Err(other),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(ToolError::Timeout);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

async fn navigate_page(
    client: &mut CdpClient,
    url: &Url,
    cfg: &BrowserConfig,
) -> Result<PageInfo, ToolError> {
    let result = client
        .call("Page.navigate", json!({ "url": url.as_str() }))
        .await?;
    if let Some(error_text) = result.get("errorText").and_then(Value::as_str)
        && !error_text.is_empty()
    {
        return Err(browser_err(format!("navigasi gagal: {error_text}")));
    }
    wait_loaded(client).await?;
    let info = page_info(client).await?;
    if !current_url_allowed(&info.url, cfg) {
        let _ = client
            .call("Page.navigate", json!({ "url": "about:blank" }))
            .await;
        return Err(ToolError::Access(format!(
            "halaman diarahkan ke URL yang tidak diizinkan: {}",
            info.url
        )));
    }
    Ok(info)
}

fn validate_current_allowed(info: &PageInfo, cfg: &BrowserConfig) -> Result<(), ToolError> {
    if current_url_allowed(&info.url, cfg) {
        Ok(())
    } else {
        Err(ToolError::Access(format!(
            "halaman aktif {} tidak ada di browser.allowed_domains",
            info.url
        )))
    }
}

fn tool_timeout(ctx: &ToolContext) -> Duration {
    Duration::from_millis(ctx.browser.timeout_ms.clamp(2_000, 120_000))
}

fn resolve_artifact_path(
    ctx: &ToolContext,
    arg: Option<String>,
    prefix: &str,
) -> Result<PathBuf, ToolError> {
    match arg {
        Some(path) if !path.trim().is_empty() => ctx
            .permissions
            .validate_path(Path::new(path.trim()))
            .map_err(crate::access),
        _ => {
            let root = ctx
                .permissions
                .primary_root()
                .ok_or_else(|| ToolError::Access("no workspace root configured".to_string()))?;
            Ok(root
                .join(".iris")
                .join("artifacts")
                .join(format!("{prefix}-{}.png", now_ms())))
        }
    }
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

pub struct NavigateTool;

#[derive(Deserialize)]
struct NavigateArgs {
    url: String,
}

#[async_trait]
impl Tool for NavigateTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "browser.navigate".to_string(),
            description: "Navigate the Iris-managed browser (dedicated profile) to an allowed http/https URL and return the loaded page title/URL.".to_string(),
            category: ToolCategory::Browser,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "http/https URL; must match browser.allowed_domains" }
                },
                "required": ["url"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let NavigateArgs { url } = parse_args(args)?;
        let target = navigation_url(&url, &ctx.browser)?;
        let (http, port) = ensure_browser(ctx).await?;
        let page = ensure_page(&http, port).await?;
        let ws_url = page
            .ws_url
            .ok_or_else(|| browser_err("target tidak memiliki webSocketDebuggerUrl"))?;
        let mut cdp = CdpClient::connect(&ws_url, tool_timeout(ctx)).await?;
        let info = navigate_page(&mut cdp, &target, &ctx.browser).await?;
        Ok(json!({
            "url": info.url,
            "title": info.title,
            "target_id": page.id,
            "managed_profile": true,
        }))
    }
}

pub struct ListPagesTool;

#[async_trait]
impl Tool for ListPagesTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "browser.list_pages".to_string(),
            description: "List pages in the Iris-managed browser that match the configured domain allowlist. Does not launch a browser.".to_string(),
            category: ToolCategory::Browser,
            risk: RiskLevel::Low,
            parameters: json!({ "type": "object", "properties": {} }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, _args: &Value) -> Result<Value, ToolError> {
        let Some((client, port)) = managed_endpoint(ctx).await? else {
            return Ok(json!({ "running": false, "pages": [] }));
        };
        let targets = list_targets(&client, port).await?;
        let mut pages = Vec::new();
        let mut blocked = 0usize;
        for target in targets.into_iter().filter(|t| t.kind == "page") {
            if current_url_allowed(&target.url, &ctx.browser) {
                pages.push(json!({
                    "id": target.id,
                    "title": target.title,
                    "url": target.url,
                }));
            } else {
                blocked += 1;
            }
        }
        Ok(json!({
            "running": true,
            "cdp_port": port,
            "pages": pages,
            "blocked_pages": blocked,
        }))
    }
}

pub struct ReadTextTool;

#[async_trait]
impl Tool for ReadTextTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "browser.read_text".to_string(),
            description: "Read visible text (document.body.innerText) from the current page in the Iris-managed browser.".to_string(),
            category: ToolCategory::Browser,
            risk: RiskLevel::Medium,
            parameters: json!({ "type": "object", "properties": {} }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, _args: &Value) -> Result<Value, ToolError> {
        let (http, port) = ensure_browser(ctx).await?;
        let page = ensure_page(&http, port).await?;
        let ws_url = page
            .ws_url
            .ok_or_else(|| browser_err("target tidak memiliki webSocketDebuggerUrl"))?;
        let mut cdp = CdpClient::connect(&ws_url, tool_timeout(ctx)).await?;
        let info = page_info(&mut cdp).await?;
        validate_current_allowed(&info, &ctx.browser)?;
        let text = cdp
            .evaluate(
                "document.body ? document.body.innerText : (document.documentElement ? document.documentElement.innerText : '')",
            )
            .await?
            .as_str()
            .unwrap_or_default()
            .to_string();
        let truncated = text.chars().count() > MAX_OUTPUT_CHARS;
        Ok(json!({
            "url": info.url,
            "title": info.title,
            "text": crate::truncate_chars(text.trim(), MAX_OUTPUT_CHARS),
            "truncated": truncated,
        }))
    }
}

pub struct ScreenshotTool;

#[derive(Deserialize)]
struct ScreenshotArgs {
    #[serde(default)]
    path: Option<String>,
}

#[async_trait]
impl Tool for ScreenshotTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "browser.screenshot".to_string(),
            description: "Capture a PNG screenshot of the current page in the Iris-managed browser and save it inside the workspace.".to_string(),
            category: ToolCategory::Browser,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative output path; defaults to .iris/artifacts/browser-<timestamp>.png" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let ScreenshotArgs { path } = parse_args(args)?;
        let output = resolve_artifact_path(ctx, path, "browser")?;
        let (http, port) = ensure_browser(ctx).await?;
        let page = ensure_page(&http, port).await?;
        let ws_url = page
            .ws_url
            .ok_or_else(|| browser_err("target tidak memiliki webSocketDebuggerUrl"))?;
        let mut cdp = CdpClient::connect(&ws_url, tool_timeout(ctx)).await?;
        let info = page_info(&mut cdp).await?;
        validate_current_allowed(&info, &ctx.browser)?;
        let result = cdp
            .call("Page.captureScreenshot", json!({ "format": "png" }))
            .await?;
        let encoded = result
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| browser_err("CDP tidak mengembalikan data screenshot"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| browser_err(format!("base64 screenshot tidak valid: {e}")))?;
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&output, &bytes)?;
        Ok(json!({
            "path": output.display().to_string(),
            "bytes": bytes.len(),
            "url": info.url,
            "title": info.title,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_allowlist_matches_exact_wildcard_and_blocks_others() {
        let rules = vec![
            "example.com".to_string(),
            "*.docs.example.org".to_string(),
            "http://localhost:3000".to_string(),
        ];
        assert!(domain_allowed("example.com", &rules));
        assert!(domain_allowed("EXAMPLE.COM.", &rules));
        assert!(domain_allowed("api.docs.example.org", &rules));
        assert!(domain_allowed("docs.example.org", &rules));
        assert!(domain_allowed("localhost", &rules));
        assert!(!domain_allowed("evil-example.com", &rules));
        assert!(!domain_allowed("example.com.evil.test", &rules));
        assert!(domain_allowed("anything.test", &["*".to_string()]));
        assert!(!domain_allowed("anything.test", &[]));
    }

    #[test]
    fn navigation_rejects_non_web_schemes_and_disallowed_domains() {
        let cfg = BrowserConfig {
            allowed_domains: vec!["example.com".to_string(), "*.allowed.test".to_string()],
            ..Default::default()
        };
        assert!(navigation_url("https://example.com/path", &cfg).is_ok());
        assert!(navigation_url("example.com", &cfg).is_ok());
        assert!(matches!(
            navigation_url("file:///C:/Windows/win.ini", &cfg),
            Err(ToolError::Access(_))
        ));
        assert!(matches!(
            navigation_url("javascript:alert(1)", &cfg),
            Err(ToolError::Access(_))
        ));
        assert!(matches!(
            navigation_url("https://evil.test", &cfg),
            Err(ToolError::Access(_))
        ));
        assert!(current_url_allowed("about:blank", &cfg));
        assert!(!current_url_allowed("chrome://settings", &cfg));
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    #[ignore = "launches a managed headless Chromium/Edge and writes under temp dir"]
    async fn managed_browser_navigates_reads_and_screenshots() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            loop {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let body = "<html><head><title>Iris Test</title></head><body><h1>Browser OK</h1><p>halo</p></body></html>";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });

        let root = std::env::temp_dir().join(format!("iris-browser-live-{}", now_ms()));
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut cfg = iris_common::IrisConfig::default();
        cfg.workspace.roots = vec![workspace.display().to_string()];
        let permissions = iris_permissions::PermissionManager::from_config(&cfg).unwrap();
        let cdp_port = free_port();
        let ctx = ToolContext {
            permissions,
            browser: BrowserConfig {
                cdp_port,
                executable: String::new(),
                allowed_domains: vec!["127.0.0.1".to_string()],
                headless: true,
                timeout_ms: 25_000,
            },
            desktop: iris_common::DesktopConfig::default(),
            data_dir: root.clone(),
        };
        let registry = crate::ToolRegistry::builtin();
        let url = format!("http://127.0.0.1:{}/", addr.port());

        let nav = registry
            .execute("browser.navigate", &ctx, &json!({ "url": url }))
            .await
            .expect("navigate should launch the managed browser");
        assert_eq!(nav["title"].as_str(), Some("Iris Test"));

        let pages = registry
            .execute("browser.list_pages", &ctx, &json!({}))
            .await
            .unwrap();
        assert_eq!(pages["running"].as_bool(), Some(true));
        assert_eq!(pages["pages"].as_array().map(Vec::len), Some(1));

        let text = registry
            .execute("browser.read_text", &ctx, &json!({}))
            .await
            .unwrap();
        let body = text["text"].as_str().unwrap_or_default();
        assert!(body.contains("Browser OK"), "unexpected text: {body}");

        let shot = registry
            .execute("browser.screenshot", &ctx, &json!({}))
            .await
            .unwrap();
        let path = PathBuf::from(shot["path"].as_str().unwrap());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(bytes.len() > 500);

        let denied = registry
            .execute(
                "browser.navigate",
                &ctx,
                &json!({ "url": format!("http://localhost:{}/", addr.port()) }),
            )
            .await;
        assert!(matches!(denied, Err(ToolError::Access(_))));

        if let Some(marker) = read_marker(&ctx) {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &marker.pid.to_string(), "/T", "/F"])
                .status();
        }
        let _ = std::fs::remove_dir_all(&root);
        drop(server);
    }
}
