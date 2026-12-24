//! Process discovery/termination helpers for the Iris Bridge worker fallback.

use std::path::Path;

use anyhow::Result;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

fn normalized_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(r"\\?\");
    trimmed.replace('/', "\\").to_ascii_lowercase()
}

fn process_image_path(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 32_768];
    let mut size = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    result.ok()?;
    Some(String::from_utf16_lossy(&buffer[..size as usize]))
}

/// Return PIDs of processes whose executable path matches `exe_path`
/// (case-insensitive Windows path comparison).
pub fn process_ids_for_executable(exe_path: &Path) -> Result<Vec<u32>> {
    let target = std::fs::canonicalize(exe_path)
        .map(|p| normalized_path(&p.to_string_lossy()))
        .unwrap_or_else(|_| normalized_path(&exe_path.to_string_lossy()));
    let mut pids = Vec::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while has_entry {
        let pid = entry.th32ProcessID;
        if pid != 0
            && let Some(path) = process_image_path(pid)
            && normalized_path(&path) == target
        {
            pids.push(pid);
        }
        has_entry = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snapshot);
    }
    Ok(pids)
}

/// Terminate every process running `exe_path` except the current process.
/// Returns the number of terminate requests that succeeded.
pub fn terminate_processes_for_executable(exe_path: &Path) -> Result<usize> {
    let current = std::process::id();
    let mut terminated = 0usize;
    for pid in process_ids_for_executable(exe_path)? {
        if pid == current {
            continue;
        }
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }) else {
            continue;
        };
        if terminate_handle(handle) {
            terminated += 1;
        }
    }
    Ok(terminated)
}

fn terminate_handle(handle: HANDLE) -> bool {
    let result = unsafe { TerminateProcess(handle, 1) }.is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    result
}
