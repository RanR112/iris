//! SQLite persistence layer for Iris: schema migrations and repositories.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

pub mod approvals;
pub mod claude_profiles;
pub mod conversations;
pub mod events;
pub mod memory;
pub mod messages;
pub mod providers;
pub mod tools;
pub mod usage;

pub use conversations::NewInitialMessage;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, DbError>;

const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../../../migrations/0001_init.sql")),
    (
        2,
        include_str!("../../../migrations/0002_provider_usage.sql"),
    ),
    (
        3,
        include_str!("../../../migrations/0003_chat_view_mode.sql"),
    ),
    (
        4,
        include_str!("../../../migrations/0004_claude_chrome_profiles.sql"),
    ),
];

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let mut conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn migrate(conn: &mut Connection) -> Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )?;
        for (version, sql) in MIGRATIONS {
            let applied: Option<i64> = conn
                .query_row(
                    "SELECT version FROM schema_migrations WHERE version = ?1",
                    params![version],
                    |row| row.get(0),
                )
                .optional()?;
            if applied.is_some() {
                continue;
            }
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![version, iris_common::now_ms()],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.lock();
        let value = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, iris_common::now_ms()],
        )?;
        Ok(())
    }
}

mod conversions {
    use iris_common::{
        Approval, ApprovalStatus, BridgeEvent, ChatViewMode, Conversation, EventStatus, MemoryItem,
        MemoryScope, Message, ProviderAccount, ProviderDescriptor, Role, ToolExecution,
        ToolExecutionStatus,
    };
    use rusqlite::Row;
    use serde_json::Value;

    pub(crate) fn parse_json(raw: String) -> Value {
        serde_json::from_str(&raw).unwrap_or(Value::Null)
    }

    pub(crate) fn row_to_conversation(row: &Row<'_>) -> rusqlite::Result<Conversation> {
        let view_mode: Option<String> = row.get("view_mode")?;
        Ok(Conversation {
            id: row.get("id")?,
            title: row.get("title")?,
            source: row.get("source")?,
            status: row.get("status")?,
            summary: row.get("summary")?,
            view_mode: view_mode
                .as_deref()
                .and_then(ChatViewMode::parse)
                .unwrap_or_default(),
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }

    pub(crate) fn row_to_message(row: &Row<'_>) -> rusqlite::Result<Message> {
        let role: String = row.get("role")?;
        Ok(Message {
            id: row.get("id")?,
            conversation_id: row.get("conversation_id")?,
            role: Role::parse(&role).unwrap_or(Role::User),
            provider: row.get("provider")?,
            account_id: row.get("account_id")?,
            source: row.get("source")?,
            content: row.get("content")?,
            idempotency_key: row.get("idempotency_key")?,
            created_at: row.get("created_at")?,
        })
    }

    pub(crate) fn row_to_event(row: &Row<'_>) -> rusqlite::Result<BridgeEvent> {
        let status: String = row.get("status")?;
        let payload: String = row.get("payload")?;
        Ok(BridgeEvent {
            id: row.get("id")?,
            event_type: row.get("event_type")?,
            conversation_id: row.get("conversation_id")?,
            payload: parse_json(payload),
            status: EventStatus::parse(&status).unwrap_or(EventStatus::Pending),
            idempotency_key: row.get("idempotency_key")?,
            attempts: row.get("attempts")?,
            last_error: row.get("last_error")?,
            created_at: row.get("created_at")?,
            processed_at: row.get("processed_at")?,
        })
    }

    pub(crate) fn row_to_memory(row: &Row<'_>) -> rusqlite::Result<MemoryItem> {
        let scope: String = row.get("scope")?;
        let conv: String = row.get("conversation_id")?;
        let metadata: String = row.get("metadata")?;
        Ok(MemoryItem {
            id: row.get("id")?,
            scope: MemoryScope::parse(&scope).unwrap_or(MemoryScope::Global),
            conversation_id: if conv.is_empty() { None } else { Some(conv) },
            key: row.get("key")?,
            content: row.get("content")?,
            metadata: parse_json(metadata),
            updated_at: row.get("updated_at")?,
        })
    }

    pub(crate) fn row_to_tool_execution(row: &Row<'_>) -> rusqlite::Result<ToolExecution> {
        let status: String = row.get("status")?;
        let arguments: String = row.get("arguments")?;
        let result: Option<String> = row.get("result")?;
        Ok(ToolExecution {
            id: row.get("id")?,
            conversation_id: row.get("conversation_id")?,
            message_id: row.get("message_id")?,
            approval_id: row.get("approval_id")?,
            tool_name: row.get("tool_name")?,
            arguments: parse_json(arguments),
            result: result.map(parse_json),
            status: ToolExecutionStatus::parse(&status).unwrap_or(ToolExecutionStatus::Error),
            idempotency_key: row.get("idempotency_key")?,
            created_at: row.get("created_at")?,
            completed_at: row.get("completed_at")?,
        })
    }

    pub(crate) fn row_to_approval(row: &Row<'_>) -> rusqlite::Result<Approval> {
        let status: String = row.get("status")?;
        let arguments: String = row.get("arguments")?;
        Ok(Approval {
            id: row.get("id")?,
            conversation_id: row.get("conversation_id")?,
            tool_name: row.get("tool_name")?,
            arguments: parse_json(arguments),
            scope: row.get("scope")?,
            status: ApprovalStatus::parse(&status).unwrap_or(ApprovalStatus::Pending),
            decision_note: row.get("decision_note")?,
            created_at: row.get("created_at")?,
            decided_at: row.get("decided_at")?,
        })
    }

    pub(crate) fn row_to_provider(row: &Row<'_>) -> rusqlite::Result<ProviderDescriptor> {
        let capabilities: String = row.get("capabilities")?;
        Ok(ProviderDescriptor {
            id: row.get("id")?,
            name: row.get("name")?,
            kind: row.get("kind")?,
            status: row.get("status")?,
            capabilities: serde_json::from_str(&capabilities).unwrap_or_default(),
            description: String::new(),
        })
    }

    pub(crate) fn row_to_account(row: &Row<'_>) -> rusqlite::Result<ProviderAccount> {
        Ok(ProviderAccount {
            id: row.get("id")?,
            provider_id: row.get("provider_id")?,
            label: row.get("label")?,
            connection_status: row.get("connection_status")?,
            created_at: row.get("created_at")?,
        })
    }
}
