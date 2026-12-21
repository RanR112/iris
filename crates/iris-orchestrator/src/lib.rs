//! Conversation orchestration, context assembly, and shared tool execution.

pub mod context;
pub mod conversation;
pub mod tool_service;

pub use context::{ContextBuilder, extractive_summary};
pub use conversation::{ConversationContext, ConversationService, NewMessage, SearchHit};
pub use tool_service::{ToolRequestResult, ToolService};
