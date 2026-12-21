use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use iris_bridge::{
    clear_worker_token, run_daemon, run_mcp, run_relay, store_worker_token_from_stdin,
};
use iris_core::IrisCore;
use iris_platform::{autostart_enabled, set_autostart};

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // Always log to stderr: stdout is reserved for MCP stdio JSON-RPC.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn print_help() {
    eprintln!(
        "Iris Bridge {version}

USAGE:
    iris-bridge mcp                      Run the Iris MCP server over stdio (for MCP clients)
    iris-bridge daemon                   Run the background IPC daemon (named pipe)
    iris-bridge relay [url]              Run the remote relay worker for a Vercel-hosted MCP gateway
    iris-bridge relay store-token        Save the worker token from stdin to Windows Credential Manager
    iris-bridge relay clear-token        Remove the saved worker token
    iris-bridge autostart enable         Start `iris-bridge daemon` when the user logs in
    iris-bridge autostart disable        Remove Iris Bridge from user autostart
    iris-bridge autostart status         Show autostart status

Relay worker environment:
    IRIS_RELAY_URL              Base URL of the Vercel deployment (or pass [url])
    IRIS_RELAY_WORKER_TOKEN     Worker bearer token (fallback: Credential Manager entry relay:worker_token)
    IRIS_RELAY_IDLE_POLL_MS     Idle poll interval (default 10000)
    IRIS_RELAY_ACTIVE_POLL_MS   Poll interval after activity (default 300)
    IRIS_RELAY_ACTIVE_WINDOW_MS How long activity polling stays fast (default 30000)
    IRIS_RELAY_HTTP_TIMEOUT_MS  Outbound HTTP timeout in ms (default 15000)
",
        version = env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    match command {
        "mcp" => {
            let core = Arc::new(IrisCore::init().context("initializing Iris Core")?);
            run_mcp(core).await
        }
        "daemon" | "run" => {
            let core = Arc::new(IrisCore::init().context("initializing Iris Core")?);
            run_daemon(core).await
        }
        "relay" => {
            let sub = args.get(1).map(String::as_str);
            match sub {
                Some("store-token") => store_worker_token_from_stdin(),
                Some("clear-token") => clear_worker_token(),
                Some("--help") | Some("-h") => {
                    eprintln!(
                        "USAGE:\n    iris-bridge relay [url]\n    iris-bridge relay store-token\n    iris-bridge relay clear-token\n\nIf [url] is omitted, IRIS_RELAY_URL is used."
                    );
                    Ok(())
                }
                Some(other) if other.starts_with("http://") || other.starts_with("https://") => {
                    let core = Arc::new(IrisCore::init().context("initializing Iris Core")?);
                    run_relay(core, Some(other.to_string())).await
                }
                Some(other) => bail!(
                    "argumen relay tidak dikenal: {other}. Pakai `iris-bridge relay [https://...]`, `store-token`, atau `clear-token`."
                ),
                None => {
                    let core = Arc::new(IrisCore::init().context("initializing Iris Core")?);
                    run_relay(core, None).await
                }
            }
        }
        "autostart" => {
            let action = args.get(1).map(String::as_str).unwrap_or("status");
            let exe: PathBuf = std::env::current_exe().context("resolving executable path")?;
            match action {
                "enable" => {
                    set_autostart(&exe, "daemon", true)?;
                    eprintln!(
                        "Iris Bridge autostart enabled: \"{}\" daemon",
                        exe.display()
                    );
                }
                "disable" => {
                    set_autostart(&exe, "daemon", false)?;
                    eprintln!("Iris Bridge autostart disabled");
                }
                "status" => {
                    eprintln!(
                        "Iris Bridge autostart is {}",
                        if autostart_enabled() {
                            "enabled"
                        } else {
                            "disabled"
                        }
                    );
                }
                other => anyhow::bail!("unknown autostart action: {other}"),
            }
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        "version" | "--version" => {
            println!("iris-bridge {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => {
            eprintln!("unknown command: {other}\n");
            print_help();
            std::process::exit(2);
        }
    }
}
