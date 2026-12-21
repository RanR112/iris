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
    Approval, ApprovalStatus, BridgeEvent, Conversation, ConversationLink, EventStatus, MemoryItem,
    MemoryScope, Message, ProviderAccount, ProviderDescriptor, ProviderUsageRecord,
    ProviderUsageSummary, Role, ToolExecution, ToolExecutionStatus,
};
