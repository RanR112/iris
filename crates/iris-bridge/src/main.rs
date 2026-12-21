use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use iris_bridge::{run_daemon, run_mcp};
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
    iris-bridge mcp                 Run the Iris MCP server over stdio (for MCP clients)
    iris-bridge daemon              Run the background IPC daemon (named pipe)
    iris-bridge autostart enable    Start `iris-bridge daemon` when the user logs in
    iris-bridge autostart disable   Remove Iris Bridge from user autostart
    iris-bridge autostart status    Show autostart status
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
