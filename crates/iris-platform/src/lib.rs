//! Windows-specific integration: named-pipe IPC, autostart, and credential storage.

pub mod autostart;
pub mod credentials;
pub mod pipe;

pub use autostart::{autostart_enabled, set_autostart};
pub use credentials::{
    CREDENTIAL_SERVICE, CredentialStore, InMemoryCredentialStore, WindowsCredentialStore,
    provider_api_key_entry, relay_worker_token_entry,
};
pub use pipe::{pipe_path, pipe_request, serve_pipe};
