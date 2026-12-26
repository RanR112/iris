//! Remote MCP relay worker.
//!
//! `iris-bridge relay` polls the Vercel-hosted Iris relay for tool calls, runs
//! them through the same `IrisMcpServer` used by stdio MCP, and posts the
//! structured result back. The worker only makes outbound HTTPS requests; no
//! inbound port is opened on the local machine.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use iris_core::IrisCore;
use iris_mcp::IrisMcpServer;
use iris_platform::{CredentialStore, WindowsCredentialStore, relay_worker_token_entry};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_RECENT_OUTCOMES: usize = 256;
const MAX_ERROR_CHARS: usize = 4_000;
const MIN_TOKEN_LEN: usize = 16;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RelayJob {
    id: String,
    tool: String,
    #[serde(default = "empty_object")]
    arguments: Value,
    /// Server-verified Claude-in-Chrome account identity attached by the
    /// gateway envelope and validated by the relay edge. Never taken from
    /// Claude-supplied tool arguments.
    #[serde(default)]
    claude_account: Option<String>,
    #[allow(dead_code)]
    created_at: i64,
    #[allow(dead_code)]
    expires_at: i64,
}

fn empty_object() -> Value {
    json!({})
}

#[derive(Debug, Clone)]
enum JobOutcome {
    Success(Value),
    Failure(String),
}

#[derive(Debug)]
enum RelayRequestError {
    Unauthorized,
    Transient(String),
}

struct RecentOutcomes {
    order: VecDeque<String>,
    entries: HashMap<String, JobOutcome>,
}

impl RecentOutcomes {
    fn new() -> Self {
        Self {
            order: VecDeque::new(),
            entries: HashMap::new(),
        }
    }

    fn get(&self, id: &str) -> Option<JobOutcome> {
        self.entries.get(id).cloned()
    }

    fn insert(&mut self, id: String, outcome: JobOutcome) {
        if self.entries.contains_key(&id) {
            return;
        }
        while self.order.len() >= MAX_RECENT_OUTCOMES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(id.clone());
        self.entries.insert(id, outcome);
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_string()
    } else {
        value.chars().take(max_chars).collect()
    }
}

fn env_ms(name: &str, default_ms: u64, min_ms: u64, max_ms: u64) -> u64 {
    match std::env::var(name) {
        Ok(raw) => match raw.trim().parse::<u64>() {
            Ok(value) => value.clamp(min_ms, max_ms),
            Err(_) => {
                tracing::warn!(env = name, "env value is not a number; using default");
                default_ms
            }
        },
        Err(_) => default_ms,
    }
}

fn normalize_relay_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        bail!(
            "IRIS_RELAY_URL is not set. Example: iris-bridge relay https://your-project.vercel.app"
        );
    }
    let parsed =
        reqwest::Url::parse(trimmed).with_context(|| format!("invalid relay URL: {trimmed}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("relay URL must use http:// or https://");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!(
            "relay URL must not contain a username/password; the token is sent via the Authorization header"
        );
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        bail!("relay URL must not contain a query or fragment");
    }
    Ok(trimmed.to_string())
}

fn resolve_worker_token() -> Result<String> {
    if let Ok(raw) = std::env::var("IRIS_RELAY_WORKER_TOKEN") {
        let token = raw.trim();
        if !token.is_empty() {
            if token.len() < MIN_TOKEN_LEN {
                bail!("IRIS_RELAY_WORKER_TOKEN is too short (minimum {MIN_TOKEN_LEN} characters)");
            }
            return Ok(token.to_string());
        }
    }

    let store = WindowsCredentialStore::default();
    match store.get(&relay_worker_token_entry())? {
        Some(raw) if !raw.trim().is_empty() => {
            let token = raw.trim();
            if token.len() < MIN_TOKEN_LEN {
                bail!(
                    "worker token in Windows Credential Manager is too short (minimum {MIN_TOKEN_LEN} characters)"
                );
            }
            Ok(token.to_string())
        }
        _ => bail!(
            "Relay worker token not found. Set IRIS_RELAY_WORKER_TOKEN or run `iris-bridge relay store-token`."
        ),
    }
}

/// Store the worker token from one line on stdin into Windows Credential
/// Manager. Reading from stdin avoids leaking the token through process
/// arguments or shell history.
pub fn store_worker_token_from_stdin() -> Result<()> {
    eprintln!(
        "Enter the relay worker token on stdin (one line, then Enter). \
         In an interactive terminal the text will be visible; use a pipe if needed:\n\
         \x20 Get-Content .\\token.txt | iris-bridge relay store-token"
    );
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .context("reading worker token from stdin")?;
    let token = line.trim();
    if token.is_empty() {
        bail!("worker token is empty");
    }
    if token.len() < MIN_TOKEN_LEN {
        bail!("worker token is too short (minimum {MIN_TOKEN_LEN} characters)");
    }
    let store = WindowsCredentialStore::default();
    store.set(&relay_worker_token_entry(), token)?;
    eprintln!(
        "Relay worker token saved to Windows Credential Manager (service Iris, username relay:worker_token)."
    );
    Ok(())
}

/// Remove the stored worker token from Windows Credential Manager.
pub fn clear_worker_token() -> Result<()> {
    let store = WindowsCredentialStore::default();
    store.delete(&relay_worker_token_entry())?;
    eprintln!("Relay worker token removed from Windows Credential Manager.");
    Ok(())
}

async fn poll_job(
    client: &Client,
    base_url: &str,
    token: &str,
) -> std::result::Result<Option<RelayJob>, RelayRequestError> {
    let response = client
        .post(format!("{base_url}/api/relay/poll"))
        .bearer_auth(token)
        .json(&json!({
            "client": "iris-bridge",
            "version": env!("CARGO_PKG_VERSION"),
        }))
        .send()
        .await
        .map_err(|e| RelayRequestError::Transient(format!("poll request failed: {e}")))?;

    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(RelayRequestError::Unauthorized);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(RelayRequestError::Transient(format!(
            "poll HTTP {}: {}",
            status.as_u16(),
            truncate_chars(body.trim(), 300)
        )));
    }

    let body: Value = response
        .json()
        .await
        .map_err(|e| RelayRequestError::Transient(format!("invalid poll response: {e}")))?;
    let job_value = body.get("job").cloned().unwrap_or(Value::Null);
    if job_value.is_null() {
        return Ok(None);
    }
    let job: RelayJob = serde_json::from_value(job_value)
        .map_err(|e| RelayRequestError::Transient(format!("invalid relay job: {e}")))?;
    if job.id.is_empty() || job.id.len() > 96 || job.tool.is_empty() || job.tool.len() > 96 {
        return Err(RelayRequestError::Transient(
            "relay job has an invalid id or tool name".to_string(),
        ));
    }
    if job
        .claude_account
        .as_deref()
        .is_some_and(|account| !matches!(account, "claude-1" | "claude-2" | "claude-3" | "claude-4"))
    {
        return Err(RelayRequestError::Transient(
            "relay job has an invalid Claude account identity".to_string(),
        ));
    }
    Ok(Some(job))
}

async fn post_result_once(
    client: &Client,
    base_url: &str,
    token: &str,
    id: &str,
    outcome: &JobOutcome,
) -> std::result::Result<(), RelayRequestError> {
    let payload = match outcome {
        JobOutcome::Success(value) => json!({
            "id": id,
            "ok": true,
            "result": value,
            "completedAt": now_ms(),
        }),
        JobOutcome::Failure(message) => json!({
            "id": id,
            "ok": false,
            "error": truncate_chars(message, MAX_ERROR_CHARS),
            "completedAt": now_ms(),
        }),
    };

    let response = client
        .post(format!("{base_url}/api/relay/result"))
        .bearer_auth(token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| RelayRequestError::Transient(format!("sending result failed: {e}")))?;

    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(RelayRequestError::Unauthorized);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(RelayRequestError::Transient(format!(
            "result HTTP {}: {}",
            status.as_u16(),
            truncate_chars(body.trim(), 300)
        )));
    }
    Ok(())
}

async fn post_result_with_retry(
    client: &Client,
    base_url: &str,
    token: &str,
    id: &str,
    outcome: &JobOutcome,
) -> std::result::Result<(), RelayRequestError> {
    let mut last_error: Option<RelayRequestError> = None;
    for attempt in 1..=3u64 {
        match post_result_once(client, base_url, token, id, outcome).await {
            Ok(()) => return Ok(()),
            Err(RelayRequestError::Unauthorized) => return Err(RelayRequestError::Unauthorized),
            Err(RelayRequestError::Transient(message)) => {
                tracing::warn!(job_id = %id, attempt, error = %message, "failed to send relay result");
                last_error = Some(RelayRequestError::Transient(message));
                if attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(300 * attempt)).await;
                }
            }
        }
    }
    Err(last_error
        .unwrap_or_else(|| RelayRequestError::Transient("sending result failed".to_string())))
}

async fn execute_job(server: &IrisMcpServer, job: &RelayJob) -> JobOutcome {
    if !job.arguments.is_object() {
        return JobOutcome::Failure("arguments must be a JSON object".to_string());
    }
    match server
        .call_tool_as(&job.tool, job.arguments.clone(), job.claude_account.as_deref())
        .await
    {
        Ok(output) if !output.is_error => JobOutcome::Success(output.value),
        Ok(output) => {
            let message = output
                .value
                .get("error")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| output.value.to_string());
            JobOutcome::Failure(message)
        }
        Err(message) => JobOutcome::Failure(message),
    }
}

/// Run the remote relay worker until the process is stopped.
///
/// Configuration:
/// - relay URL: explicit `url` argument or `IRIS_RELAY_URL`
/// - worker token: `IRIS_RELAY_WORKER_TOKEN` or Windows Credential Manager
///   (`relay:worker_token`)
/// - polling: `IRIS_RELAY_IDLE_POLL_MS` (default 10000, min 250),
///   `IRIS_RELAY_ACTIVE_POLL_MS` (default 300, min 100),
///   `IRIS_RELAY_ACTIVE_WINDOW_MS` (default 30000)
pub async fn run_relay(core: Arc<IrisCore>, url_override: Option<String>) -> Result<()> {
    let Some(_instance) =
        iris_platform::try_acquire_single_instance("Local\\IrisBridgeRelayWorker")?
    else {
        tracing::info!("another relay worker is already running; exiting this process");
        return Ok(());
    };
    let raw_url = url_override
        .or_else(|| std::env::var("IRIS_RELAY_URL").ok())
        .ok_or_else(|| {
            anyhow!(
                "IRIS_RELAY_URL is not set; example: iris-bridge relay https://your-project.vercel.app"
            )
        })?;
    let base_url = normalize_relay_url(&raw_url)?;
    let token = resolve_worker_token()?;

    let idle_ms = env_ms("IRIS_RELAY_IDLE_POLL_MS", 10_000, 250, 60_000);
    let active_ms = env_ms("IRIS_RELAY_ACTIVE_POLL_MS", 300, 100, 5_000);
    let active_window_ms = env_ms("IRIS_RELAY_ACTIVE_WINDOW_MS", 30_000, 1_000, 300_000);
    let http_timeout_ms = env_ms("IRIS_RELAY_HTTP_TIMEOUT_MS", 15_000, 2_000, 60_000);

    let client = Client::builder()
        .timeout(Duration::from_millis(http_timeout_ms))
        .build()
        .context("creating HTTP client for relay")?;
    let server = IrisMcpServer::new(Arc::clone(&core));
    let control_pipe = format!("{}_relay", core.config().bridge.pipe_name);
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    {
        let control_pipe = control_pipe.clone();
        tokio::spawn(async move {
            let result = iris_platform::serve_pipe_until(&control_pipe, move |request| {
                let wants_shutdown = request.get("cmd").and_then(Value::as_str) == Some("shutdown");
                if wants_shutdown {
                    let _ = shutdown_tx.send(true);
                    (
                        json!({ "ok": true, "data": { "shutting_down": true } }),
                        true,
                    )
                } else {
                    (json!({ "ok": false, "error": "unknown command" }), false)
                }
            })
            .await;
            if let Err(err) = result {
                tracing::debug!(error = %err, "relay control pipe stopped");
            }
        });
    }
    let mut recent = RecentOutcomes::new();
    let mut active_until = Instant::now() + Duration::from_millis(active_window_ms);
    let mut error_streak: u32 = 0;

    tracing::info!(
        relay_url = %base_url,
        control_pipe = %control_pipe,
        idle_poll_ms = idle_ms,
        active_poll_ms = active_ms,
        "Iris remote relay worker active (outbound connections only)"
    );

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        let polled = tokio::select! {
            result = poll_job(&client, &base_url, &token) => result,
            changed = shutdown_rx.changed() => {
                if changed.is_ok() && *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
        };
        match polled {
            Ok(Some(job)) => {
                error_streak = 0;
                active_until = Instant::now() + Duration::from_millis(active_window_ms);
                let started = Instant::now();
                let outcome = match recent.get(&job.id) {
                    Some(cached) => {
                        tracing::info!(job_id = %job.id, tool = %job.tool, "resending relay result from cache");
                        cached
                    }
                    None => {
                        let outcome = execute_job(&server, &job).await;
                        recent.insert(job.id.clone(), outcome.clone());
                        outcome
                    }
                };

                match post_result_with_retry(&client, &base_url, &token, &job.id, &outcome).await {
                    Ok(()) => {
                        tracing::info!(
                            job_id = %job.id,
                            tool = %job.tool,
                            ok = matches!(outcome, JobOutcome::Success(_)),
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            "relay job finished"
                        );
                    }
                    Err(RelayRequestError::Unauthorized) => {
                        bail!(
                            "relay server rejected the worker token while sending the result (401/403). Make sure IRIS_RELAY_WORKER_TOKEN matches the one in Vercel."
                        );
                    }
                    Err(RelayRequestError::Transient(message)) => {
                        tracing::error!(
                            job_id = %job.id,
                            error = %message,
                            "failed to send relay result after retries; will use cache if the job is claimed again"
                        );
                    }
                }
            }
            Ok(None) => {
                error_streak = 0;
                let delay_ms = if Instant::now() < active_until {
                    active_ms
                } else {
                    idle_ms
                };
                if wait_or_shutdown(delay_ms, &mut shutdown_rx).await {
                    break;
                }
            }
            Err(RelayRequestError::Unauthorized) => {
                bail!(
                    "relay server rejected the worker token (401/403). Make sure IRIS_RELAY_WORKER_TOKEN matches the one in Vercel."
                );
            }
            Err(RelayRequestError::Transient(message)) => {
                error_streak = error_streak.saturating_add(1);
                let shift = (error_streak - 1).min(5);
                let delay_ms = (1_000u64 << shift).min(30_000);
                tracing::warn!(
                    error = %message,
                    retry_in_ms = delay_ms,
                    "relay poll failed; retrying"
                );
                if wait_or_shutdown(delay_ms, &mut shutdown_rx).await {
                    break;
                }
            }
        }
    }
    tracing::info!("relay worker stopped due to shutdown request");
    Ok(())
}

async fn wait_or_shutdown(ms: u64, shutdown_rx: &mut tokio::sync::watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(ms)) => *shutdown_rx.borrow(),
        changed = shutdown_rx.changed() => changed.is_ok() && *shutdown_rx.borrow(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_url_normalization_rejects_unsafe_forms() {
        assert_eq!(
            normalize_relay_url("https://iris.example.vercel.app/").unwrap(),
            "https://iris.example.vercel.app"
        );
        assert!(normalize_relay_url("ftp://example.com").is_err());
        assert!(normalize_relay_url("https://user:pass@example.com").is_err());
        assert!(normalize_relay_url("https://example.com?token=x").is_err());
        assert!(normalize_relay_url("   ").is_err());
    }

    #[test]
    fn recent_outcomes_cache_is_bounded_and_returns_clones() {
        let mut recent = RecentOutcomes::new();
        for i in 0..(MAX_RECENT_OUTCOMES + 5) {
            recent.insert(format!("job-{i}"), JobOutcome::Success(json!({ "i": i })));
        }
        assert!(recent.get("job-0").is_none());
        assert!(
            recent
                .get(&format!("job-{}", MAX_RECENT_OUTCOMES + 4))
                .is_some()
        );
        assert!(
            recent
                .get(&format!("job-{}", MAX_RECENT_OUTCOMES))
                .is_some()
        );
    }

    #[test]
    fn truncation_respects_character_boundaries() {
        let text = "é".repeat(20);
        let truncated = truncate_chars(&text, 5);
        assert_eq!(truncated.chars().count(), 5);
    }

    #[test]
    fn relay_job_decodes_verified_claude_identity_separately_from_arguments() {
        let job: RelayJob = serde_json::from_value(json!({
            "id": "job-1",
            "tool": "append_message",
            "arguments": { "conversation_id": "conv-1", "role": "user", "content": "hi" },
            "claudeAccount": "claude-2",
            "createdAt": 1_700_000_000_000i64,
            "expiresAt": 1_700_000_005_000i64
        }))
        .unwrap();
        assert_eq!(job.claude_account.as_deref(), Some("claude-2"));
        assert!(job.arguments.get("_iris_identity").is_none());
        assert_eq!(job.arguments["conversation_id"], "conv-1");

        let legacy: RelayJob = serde_json::from_value(json!({
            "id": "job-2",
            "tool": "get_active_conversation",
            "arguments": {},
            "createdAt": 1,
            "expiresAt": 2
        }))
        .unwrap();
        assert_eq!(legacy.claude_account, None);
    }
}
