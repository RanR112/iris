//! Windows-specific integration: named-pipe IPC, autostart, and credential storage.

pub mod autostart;
pub mod credentials;
pub mod pipe;
pub mod process;
pub mod single_instance;

pub use autostart::{autostart_enabled, set_autostart};
pub use credentials::{
    CREDENTIAL_SERVICE, CredentialStore, InMemoryCredentialStore, WindowsCredentialStore,
    provider_api_key_entry, relay_worker_token_entry,
};
pub use pipe::{pipe_is_available, pipe_path, pipe_request, serve_pipe, serve_pipe_until};
pub use process::{process_ids_for_executable, terminate_processes_for_executable};
pub use single_instance::{SingleInstance, try_acquire_single_instance};
