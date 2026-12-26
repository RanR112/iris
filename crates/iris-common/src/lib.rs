//! Shared Iris domain types, identifiers, and configuration.

pub mod config;
pub mod ids;
pub mod models;

pub use config::{
    BridgeConfig, BrowserConfig, ContextConfig, DesktopConfig, IrisConfig, IrisPaths,
    PermissionAction, PermissionConfig, ProvidersConfig, WorkspaceConfig, default_config,
    ensure_workspace_roots, load_config, paths, save_config,
};
pub use ids::{new_id, now_ms};
pub use models::{
    Approval, ApprovalStatus, BridgeEvent, CLAUDE_ACCOUNT_SLOTS, ChatViewMode,
    ClaudeChromeProfileBinding, Conversation, ConversationLink, EventStatus, MemoryItem,
    MemoryScope, Message, ProviderAccount, ProviderDescriptor, ProviderUsageRecord,
    ProviderUsageSummary, Role, ToolExecution, ToolExecutionStatus, claude_account_id,
    claude_panel_label, is_claude_account_id, is_claude_panel_provider,
};
