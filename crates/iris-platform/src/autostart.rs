//! Per-user Windows autostart via the `HKCU\...\Run` registry key.
//! A user-session background process is the MVP choice; a Windows Service can
//! replace this later without changing the bridge API.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "IrisBridge";

/// Enable or disable autostart of Iris Bridge for the current user.
pub fn set_autostart(exe: &Path, args: &str, enabled: bool) -> Result<()> {
    if enabled {
        if !exe.exists() {
            bail!("executable not found: {}", exe.display());
        }
        let command = format!("\"{}\" {}", exe.display(), args.trim());
        let output = Command::new("reg")
            .args([
                "add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &command, "/f",
            ])
            .output()
            .context("running reg add")?;
        if !output.status.success() {
            bail!(
                "reg add failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
    } else {
        let output = Command::new("reg")
            .args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])
            .output()
            .context("running reg delete")?;
        // Deleting a missing value returns an error; treat as already disabled.
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
            if !stderr.contains("unable to find") && !stderr.contains("tidak dapat menemukan") {
                bail!("reg delete failed: {}", stderr.trim());
            }
        }
    }
    Ok(())
}

pub fn autostart_enabled() -> bool {
    Command::new("reg")
        .args(["query", RUN_KEY, "/v", VALUE_NAME])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
