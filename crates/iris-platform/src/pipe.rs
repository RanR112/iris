//! Local IPC between Iris Desktop and Iris Bridge over Windows named pipes.
//! Messages are newline-delimited JSON objects.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Full pipe path, e.g. `\\.\pipe\iris_bridge`.
pub fn pipe_path(name: &str) -> String {
    let cleaned = name.trim().trim_start_matches(r"\\.\pipe\");
    format!(r"\\.\pipe\{cleaned}")
}

/// Check whether a bridge daemon is already listening on the named pipe.
pub fn pipe_is_available(pipe_name: &str) -> bool {
    let path = pipe_path(pipe_name);
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(&path)
        .is_ok()
}

/// Send one request and wait for one response. Retries briefly while the
/// bridge is creating its next pipe instance.
pub async fn pipe_request(pipe_name: &str, request: &Value) -> Result<Value> {
    let path = pipe_path(pipe_name);
    let mut last_error = None;
    for attempt in 0..10 {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(&path) {
            Ok(stream) => {
                let (read_half, mut write_half) = tokio::io::split(stream);
                let mut line = serde_json::to_string(request)?;
                line.push('\n');
                write_half.write_all(line.as_bytes()).await?;
                write_half.flush().await?;
                let mut reader = BufReader::new(read_half);
                let mut response = String::new();
                let read =
                    tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut response))
                        .await
                        .context("timed out waiting for bridge response")??;
                if read == 0 {
                    bail!("bridge closed the pipe without responding");
                }
                return serde_json::from_str(response.trim())
                    .context("bridge returned invalid JSON");
            }
            Err(e) => {
                last_error = Some(anyhow::anyhow!("{e}"));
            }
        }
        if attempt < 9 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("cannot connect to {path}")))
}

/// Run the named-pipe server. `handler` receives a parsed request JSON and
/// returns the response JSON. Each connection may carry multiple requests.
pub async fn serve_pipe<F>(pipe_name: &str, handler: F) -> Result<()>
where
    F: Fn(Value) -> Value + Send + Sync + 'static,
{
    serve_pipe_until(pipe_name, move |request| (handler(request), false)).await
}

/// Run the named-pipe server until `handler` returns `stop = true`.
/// When a handler requests shutdown, the current response is flushed first,
/// then the listening pipe is closed and the accept loop exits cleanly.
pub async fn serve_pipe_until<F>(pipe_name: &str, handler: F) -> Result<()>
where
    F: Fn(Value) -> (Value, bool) + Send + Sync + 'static,
{
    use tokio::net::windows::named_pipe::ServerOptions;

    let path = pipe_path(pipe_name);
    let handler = Arc::new(handler);
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&path)
        .with_context(|| format!("creating named pipe {path}"))?;
    tracing::info!(pipe = %path, "bridge pipe listening");
    loop {
        tokio::select! {
            connected = server.connect() => {
                connected?;
                let connected = server;
                server = ServerOptions::new().create(&path)?;
                let handler = Arc::clone(&handler);
                let stop_tx = stop_tx.clone();
                tokio::spawn(async move {
                    if let Err(err) = handle_connection_until(connected, handler, stop_tx).await {
                        tracing::debug!(error = %err, "pipe connection ended");
                    }
                });
            }
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
        }
    }
    tracing::info!(pipe = %path, "bridge pipe stopped");
    Ok(())
}

async fn handle_connection_until<F>(
    stream: tokio::net::windows::named_pipe::NamedPipeServer,
    handler: Arc<F>,
    stop_tx: tokio::sync::watch::Sender<bool>,
) -> Result<()>
where
    F: Fn(Value) -> (Value, bool) + Send + Sync + 'static,
{
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (response, stop) = match serde_json::from_str::<Value>(trimmed) {
            Ok(request) => handler(request),
            Err(e) => (
                serde_json::json!({ "ok": false, "error": format!("invalid JSON request: {e}") }),
                false,
            ),
        };
        let mut out = serde_json::to_string(&response)?;
        out.push('\n');
        write_half.write_all(out.as_bytes()).await?;
        write_half.flush().await?;
        if stop {
            let _ = stop_tx.send(true);
            break;
        }
    }
    Ok(())
}
