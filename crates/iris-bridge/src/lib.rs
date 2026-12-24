//! Iris Bridge: background process that keeps the MCP server and local IPC
//! available even when Iris Desktop is closed.

use std::sync::Arc;
use std::time::Duration;

use iris_core::IrisCore;
use iris_mcp::IrisMcpServer;
use serde_json::{Value, json};

mod relay;
pub use relay::{clear_worker_token, run_relay, store_worker_token_from_stdin};

/// Run the MCP server over stdio. Logs go to stderr so stdout stays a clean
/// JSON-RPC channel.
pub async fn run_mcp(core: Arc<IrisCore>) -> anyhow::Result<()> {
    let server = IrisMcpServer::new(core);
    server.serve_stdio().await
}

/// Handle one named-pipe request. Keep responses small and read-only for now;
/// write operations still happen through MCP tools or approved UI actions.
pub fn handle_pipe_request(core: &IrisCore, request: Value) -> Value {
    match dispatch_pipe_request(core, &request) {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

fn dispatch_pipe_request(core: &IrisCore, request: &Value) -> anyhow::Result<Value> {
    let cmd = request
        .get("cmd")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match cmd {
        "ping" => Ok(
            json!({ "pong": true, "service": "iris-bridge", "version": env!("CARGO_PKG_VERSION") }),
        ),
        "status" => {
            let conversations = core.list_conversations(1000)?.len();
            let pending_approvals = core.pending_approvals()?.len();
            let event_counts = core.event_counts()?;
            let active = core.active_conversation()?;
            Ok(json!({
                "service": "iris-bridge",
                "version": env!("CARGO_PKG_VERSION"),
                "data_dir": core.data_dir().display().to_string(),
                "conversations": conversations,
                "active_conversation_id": active.map(|c| c.id),
                "pending_approvals": pending_approvals,
                "event_counts": event_counts,
                "workspace_roots": core.workspace_roots().iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            }))
        }
        "shutdown" => Ok(json!({ "shutting_down": true })),
        "events" => {
            let limit = request
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 200) as usize;
            let events = core.db().pending_events(limit)?;
            Ok(json!({ "events": events }))
        }
        "approvals" => {
            let approvals = core.pending_approvals()?;
            Ok(json!({ "approvals": approvals }))
        }
        other => Err(anyhow::anyhow!("unknown command: {other}")),
    }
}

/// Run the background daemon: named-pipe IPC server + periodic event retry.
pub async fn run_daemon(core: Arc<IrisCore>) -> anyhow::Result<()> {
    let pipe_name = core.config().bridge.pipe_name.clone();
    let _ = core.recover_events();
    let retry_core = Arc::clone(&core);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            match retry_core.db().retry_failed_events(5) {
                Ok(n) if n > 0 => tracing::info!(requeued = n, "retried failed bridge events"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "event retry failed"),
            }
        }
    });
    iris_platform::serve_pipe_until(&pipe_name, move |request| {
        let wants_shutdown = request.get("cmd").and_then(Value::as_str) == Some("shutdown");
        let response = handle_pipe_request(&core, request);
        let accepted = response.get("ok").and_then(Value::as_bool) == Some(true);
        (response, wants_shutdown && accepted)
    })
    .await
}
