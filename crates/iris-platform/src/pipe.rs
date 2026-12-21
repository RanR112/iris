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
    use tokio::net::windows::named_pipe::ServerOptions;

    let path = pipe_path(pipe_name);
    let handler = Arc::new(handler);
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&path)
        .with_context(|| format!("creating named pipe {path}"))?;
    tracing::info!(pipe = %path, "bridge pipe listening");
    loop {
        server.connect().await?;
        let connected = server;
        server = ServerOptions::new().create(&path)?;
        let handler = Arc::clone(&handler);
        tokio::spawn(async move {
            if let Err(err) = handle_connection(connected, handler).await {
                tracing::debug!(error = %err, "pipe connection ended");
            }
        });
    }
}

async fn handle_connection<F>(
    stream: tokio::net::windows::named_pipe::NamedPipeServer,
    handler: Arc<F>,
) -> Result<()>
where
    F: Fn(Value) -> Value + Send + Sync + 'static,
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
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(request) => handler(request),
            Err(e) => {
                serde_json::json!({ "ok": false, "error": format!("invalid JSON request: {e}") })
            }
        };
        let mut out = serde_json::to_string(&response)?;
        out.push('\n');
        write_half.write_all(out.as_bytes()).await?;
        write_half.flush().await?;
    }
    Ok(())
}
