//! Session-local single-instance guard backed by a Windows named mutex.

use anyhow::{Context, Result};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::PCWSTR;

/// Owns a held named mutex for as long as the value is alive. Closing the
/// process handle (or dropping this value) releases the name.
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
}

// SAFETY: the mutex handle is only closed from Drop; it is not used for
// pointer arithmetic or shared mutable access.
unsafe impl Send for SingleInstance {}
unsafe impl Sync for SingleInstance {}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Acquire a named mutex owned by the current user session. Returns `Ok(None)`
/// when another process (or another value in this process) already holds it.
pub fn try_acquire_single_instance(name: &str) -> Result<Option<SingleInstance>> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) }
        .context("creating single-instance named mutex")?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Ok(None);
    }
    Ok(Some(SingleInstance { handle }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn second_acquire_fails_until_first_is_dropped() {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("Local\\IrisBridgeTestMutex-{}-{id}", std::process::id());
        let first = try_acquire_single_instance(&name).unwrap();
        assert!(first.is_some());
        assert!(try_acquire_single_instance(&name).unwrap().is_none());
        drop(first);
        let third = try_acquire_single_instance(&name).unwrap();
        assert!(third.is_some());
    }
}
