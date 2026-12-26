use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

/// Fixed slots for the four Claude-in-Chrome accounts. The number is assigned
/// once and never shifted when Chrome profile order changes later.
pub const CLAUDE_ACCOUNT_SLOTS: [u8; 4] = [1, 2, 3, 4];

/// Reserved provider/account ids for read-only Claude-in-Chrome panels.
pub fn claude_account_id(slot: u8) -> Option<&'static str> {
    match slot {
        1 => Some("claude-1"),
        2 => Some("claude-2"),
        3 => Some("claude-3"),
        4 => Some("claude-4"),
        _ => None,
    }
}

pub fn is_claude_account_id(value: &str) -> bool {
    matches!(value, "claude-1" | "claude-2" | "claude-3" | "claude-4")
}

/// Display label for a reserved Claude account id (`claude-2` -> `Claude 2`).
pub fn claude_panel_label(value: &str) -> Option<&'static str> {
    match value {
        "claude-1" => Some("Claude 1"),
        "claude-2" => Some("Claude 2"),
        "claude-3" => Some("Claude 3"),
        "claude-4" => Some("Claude 4"),
        _ => None,
    }
}

/// True for provider keys that belong to the external, read-only Claude
/// panels. These must never be used as routing/handoff/delegation targets.
pub fn is_claude_panel_provider(value: &str) -> bool {
    is_claude_account_id(value)
}

/// Manually selected pairing between a Chrome profile and a Claude slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaudeChromeProfileBinding {
    pub slot: u8,
    pub profile_key: String,
    pub profile_name: String,
    pub confirmed_at: i64,
}

/// How a chat conversation displays its messages in the desktop UI.
/// This is presentation-only: providers always read the full history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatViewMode {
    #[default]
    Combined,
    PerProvider,
}

impl ChatViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Combined => "combined",
            Self::PerProvider => "per_provider",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "combined" => Some(Self::Combined),
            "per_provider" => Some(Self::PerProvider),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub source: String,
    pub status: String,
    pub summary: Option<String>,
    #[serde(default)]
    pub view_mode: ChatViewMode,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub role: Role,
    pub provider: Option<String>,
    pub account_id: Option<String>,
    pub source: String,
    pub content: String,
    pub idempotency_key: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationLink {
    pub conversation_id: String,
    pub external_client: String,
    pub external_reference: String,
    pub linked_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    Pending,
    Processing,
    Completed,
    Failed,
}

impl EventStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Processing => "processing",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "processing" => Some(Self::Processing),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeEvent {
    pub id: String,
    pub event_type: String,
    pub conversation_id: String,
    pub payload: Value,
    pub status: EventStatus,
    pub idempotency_key: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub processed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolExecutionStatus {
    PendingApproval,
    Running,
    Success,
    Error,
    Denied,
}

impl ToolExecutionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PendingApproval => "pending_approval",
            Self::Running => "running",
            Self::Success => "success",
            Self::Error => "error",
            Self::Denied => "denied",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending_approval" => Some(Self::PendingApproval),
            "running" => Some(Self::Running),
            "success" => Some(Self::Success),
            "error" => Some(Self::Error),
            "denied" => Some(Self::Denied),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolExecution {
    pub id: String,
    pub conversation_id: Option<String>,
    pub message_id: Option<String>,
    pub approval_id: Option<String>,
    pub tool_name: String,
    pub arguments: Value,
    pub result: Option<Value>,
    pub status: ToolExecutionStatus,
    pub idempotency_key: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Global,
    Conversation,
}

impl MemoryScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Conversation => "conversation",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "global" => Some(Self::Global),
            "conversation" => Some(Self::Conversation),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryItem {
    pub id: String,
    pub scope: MemoryScope,
    pub conversation_id: Option<String>,
    pub key: String,
    pub content: String,
    pub metadata: Value,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
}

impl ApprovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "denied" => Some(Self::Denied),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    pub conversation_id: Option<String>,
    pub tool_name: String,
    pub arguments: Value,
    pub scope: String,
    pub status: ApprovalStatus,
    pub decision_note: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub capabilities: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderAccount {
    pub id: String,
    pub provider_id: String,
    pub label: String,
    pub connection_status: String,
    pub created_at: i64,
}

/// One recorded provider request with normalized token usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageRecord {
    pub id: String,
    pub provider_id: String,
    pub conversation_id: Option<String>,
    pub message_id: Option<String>,
    pub model: Option<String>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub raw_usage: Option<Value>,
    pub created_at: i64,
}

/// Aggregated usage for a provider, as reported by provider APIs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProviderUsageSummary {
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub last_used_at: Option<i64>,
}
