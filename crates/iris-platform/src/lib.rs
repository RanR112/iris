//! Windows-specific integration: named-pipe IPC and user-session autostart.

pub mod autostart;
pub mod pipe;

pub use autostart::{autostart_enabled, set_autostart};
pub use pipe::{pipe_path, pipe_request, serve_pipe};
