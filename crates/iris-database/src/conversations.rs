use iris_common::{ChatViewMode, Conversation, now_ms};
use rusqlite::{OptionalExtension, params};

use crate::{Database, DbError, Result, conversions::row_to_conversation};

pub struct NewInitialMessage<'a> {
    pub role: &'a str,
    pub content: &'a str,
    pub source: &'a str,
    pub provider: Option<&'a str>,
}

impl Database {
    pub fn create_conversation(&self, title: &str, source: &str) -> Result<Conversation> {
        let now = now_ms();
        let conv = Conversation {
            id: iris_common::new_id("conv"),
            title: title.trim().to_string(),
            source: source.to_string(),
            status: "active".to_string(),
            summary: None,
            view_mode: ChatViewMode::Combined,
            created_at: now,
            updated_at: now,
        };
        let conn = self.lock();
        conn.execute(
            "INSERT INTO conversations (id, title, source, status, summary, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                conv.id,
                conv.title,
                conv.source,
                conv.status,
                conv.summary,
                conv.created_at,
                conv.updated_at
            ],
        )?;
        Ok(conv)
    }

    /// Create a conversation, an optional initial message, and its
    /// `conversation.created` event atomically. Retrying with the same
    /// idempotency key returns the existing conversation and `created = false`.
    pub fn create_conversation_with_initial(
        &self,
        title: &str,
        source: &str,
        initial: Option<NewInitialMessage<'_>>,
        event_idempotency_key: &str,
    ) -> Result<(Conversation, bool)> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        if let Some(existing_event) = tx
            .query_row(
                "SELECT conversation_id FROM bridge_events WHERE idempotency_key = ?1",
                params![event_idempotency_key],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            let conv = tx.query_row(
                "SELECT * FROM conversations WHERE id = ?1",
                params![existing_event],
                row_to_conversation,
            )?;
            tx.commit()?;
            return Ok((conv, false));
        }

        let now = now_ms();
        let conv = Conversation {
            id: iris_common::new_id("conv"),
            title: if title.trim().is_empty() {
                "Shared conversation".to_string()
            } else {
                title.trim().to_string()
            },
            source: source.to_string(),
            status: "active".to_string(),
            summary: None,
            view_mode: ChatViewMode::Combined,
            created_at: now,
            updated_at: now,
        };
        tx.execute(
            "INSERT INTO conversations (id, title, source, status, summary, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                conv.id,
                conv.title,
                conv.source,
                conv.status,
                conv.summary,
                conv.created_at,
                conv.updated_at
            ],
        )?;

        let mut payload = serde_json::json!({ "conversation": conv });
        if let Some(msg) = initial
            && !msg.content.trim().is_empty()
        {
            let message_id = iris_common::new_id("msg");
            tx.execute(
                "INSERT INTO messages (id, conversation_id, role, provider, account_id, source, content, idempotency_key, created_at)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, NULL, ?7)",
                params![
                    message_id,
                    conv.id,
                    msg.role,
                    msg.provider,
                    msg.source,
                    msg.content,
                    now
                ],
            )?;
            payload["initial_message_id"] = serde_json::Value::String(message_id);
        }

        let event_id = iris_common::new_id("evt");
        tx.execute(
            "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
             VALUES (?1, 'conversation.created', ?2, ?3, 'pending', ?4, 0, ?5)",
            params![
                event_id,
                conv.id,
                serde_json::to_string(&payload)?,
                event_idempotency_key,
                now
            ],
        )?;
        tx.commit()?;
        Ok((conv, true))
    }

    pub fn get_conversation(&self, id: &str) -> Result<Option<Conversation>> {
        let conn = self.lock();
        let conv = conn
            .query_row(
                "SELECT * FROM conversations WHERE id = ?1",
                params![id],
                row_to_conversation,
            )
            .optional()?;
        Ok(conv)
    }

    pub fn require_conversation(&self, id: &str) -> Result<Conversation> {
        self.get_conversation(id)?
            .ok_or_else(|| DbError::NotFound(format!("conversation {id}")))
    }

    pub fn list_conversations(&self, limit: usize) -> Result<Vec<Conversation>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM conversations ORDER BY updated_at DESC, created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_conversation)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn touch_conversation(&self, id: &str, at: i64) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![at, id],
        )?;
        Ok(())
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> Result<Conversation> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE conversations SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title.trim(), now_ms(), id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("conversation {id}")));
        }
        drop(conn);
        self.require_conversation(id)
    }

    /// Persist the presentation mode for a conversation without changing its
    /// `updated_at` ordering in the sidebar.
    pub fn set_conversation_view_mode(&self, id: &str, mode: ChatViewMode) -> Result<Conversation> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE conversations SET view_mode = ?1 WHERE id = ?2",
            params![mode.as_str(), id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("conversation {id}")));
        }
        drop(conn);
        self.require_conversation(id)
    }

    pub fn set_active_conversation(&self, id: &str) -> Result<()> {
        self.require_conversation(id)?;
        self.set_setting("active_conversation_id", id)
    }

    pub fn get_active_conversation(&self) -> Result<Option<Conversation>> {
        let Some(id) = self.get_setting("active_conversation_id")? else {
            return Ok(None);
        };
        self.get_conversation(&id)
    }

    pub fn add_conversation_link(
        &self,
        conversation_id: &str,
        external_client: &str,
        external_reference: &str,
    ) -> Result<(iris_common::ConversationLink, bool)> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let now = now_ms();
        tx.execute(
            "INSERT OR IGNORE INTO conversation_links (conversation_id, external_client, external_reference, linked_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![conversation_id, external_client, external_reference, now],
        )?;
        let link = tx.query_row(
            "SELECT conversation_id, external_client, external_reference, linked_at
             FROM conversation_links
             WHERE conversation_id = ?1 AND external_client = ?2 AND external_reference = ?3",
            params![conversation_id, external_client, external_reference],
            |row| {
                Ok(iris_common::ConversationLink {
                    conversation_id: row.get(0)?,
                    external_client: row.get(1)?,
                    external_reference: row.get(2)?,
                    linked_at: row.get(3)?,
                })
            },
        )?;
        let key =
            format!("conversation.linked:{conversation_id}:{external_client}:{external_reference}");
        let existed: Option<String> = tx
            .query_row(
                "SELECT id FROM bridge_events WHERE idempotency_key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        let created = existed.is_none();
        if created {
            let payload = serde_json::json!({ "link": link, "conversation": conversation_id });
            tx.execute(
                "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
                 VALUES (?1, 'conversation.linked', ?2, ?3, 'pending', ?4, 0, ?5)",
                params![
                    iris_common::new_id("evt"),
                    conversation_id,
                    serde_json::to_string(&payload)?,
                    key,
                    now
                ],
            )?;
            tx.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![now, conversation_id],
            )?;
        }
        tx.commit()?;
        Ok((link, created))
    }

    pub fn list_conversation_links(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<iris_common::ConversationLink>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT conversation_id, external_client, external_reference, linked_at
             FROM conversation_links WHERE conversation_id = ?1 ORDER BY linked_at",
        )?;
        let rows = stmt.query_map(params![conversation_id], |row| {
            Ok(iris_common::ConversationLink {
                conversation_id: row.get(0)?,
                external_client: row.get(1)?,
                external_reference: row.get(2)?,
                linked_at: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Case-insensitive substring search across conversation titles and summaries.
    pub fn search_conversations(&self, query: &str, limit: usize) -> Result<Vec<Conversation>> {
        let escaped = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM conversations
             WHERE title LIKE ?1 ESCAPE '\\' OR summary LIKE ?1 ESCAPE '\\'
             ORDER BY updated_at DESC, created_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], row_to_conversation)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Remove a conversation link and enqueue `conversation.unlinked`.
    pub fn remove_conversation_link(
        &self,
        conversation_id: &str,
        external_client: &str,
        external_reference: &str,
    ) -> Result<bool> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "DELETE FROM conversation_links
             WHERE conversation_id = ?1 AND external_client = ?2 AND external_reference = ?3",
            params![conversation_id, external_client, external_reference],
        )?;
        if changed > 0 {
            let now = now_ms();
            let event_id = iris_common::new_id("evt");
            let payload = serde_json::json!({
                "conversation_id": conversation_id,
                "external_client": external_client,
                "external_reference": external_reference,
            });
            tx.execute(
                "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
                 VALUES (?1, 'conversation.unlinked', ?2, ?3, 'pending', ?4, 0, ?5)",
                params![
                    event_id,
                    conversation_id,
                    serde_json::to_string(&payload)?,
                    format!("conversation.unlinked:{event_id}"),
                    now
                ],
            )?;
            tx.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![now, conversation_id],
            )?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Update summary and enqueue an event atomically.
    pub fn update_conversation_summary(
        &self,
        conversation_id: &str,
        summary: &str,
    ) -> Result<Conversation> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let now = now_ms();
        let changed = tx.execute(
            "UPDATE conversations SET summary = ?1, updated_at = ?2 WHERE id = ?3",
            params![summary, now, conversation_id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("conversation {conversation_id}")));
        }
        let event_id = iris_common::new_id("evt");
        let payload = serde_json::json!({
            "conversation_id": conversation_id,
            "summary": summary,
        });
        tx.execute(
            "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
             VALUES (?1, 'conversation.summary_updated', ?2, ?3, 'pending', ?4, 0, ?5)",
            params![
                event_id,
                conversation_id,
                serde_json::to_string(&payload)?,
                format!("conversation.summary_updated:{event_id}"),
                now
            ],
        )?;
        let conv = tx.query_row(
            "SELECT * FROM conversations WHERE id = ?1",
            params![conversation_id],
            row_to_conversation,
        )?;
        tx.commit()?;
        Ok(conv)
    }
}
