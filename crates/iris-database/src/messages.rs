use iris_common::{Message, now_ms};
use rusqlite::{OptionalExtension, params};

use crate::{Database, Result, conversions::row_to_message};

impl Database {
    /// Insert a message and enqueue `message.appended` atomically.
    /// If `message.idempotency_key` (or the message id) already exists, the
    /// stored message is returned with `inserted = false` and no event is added.
    pub fn append_message_with_event(&self, message: &Message) -> Result<(Message, bool)> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        if let Some(key) = &message.idempotency_key
            && let Some(existing) = tx
                .query_row(
                    "SELECT * FROM messages WHERE idempotency_key = ?1",
                    params![key],
                    row_to_message,
                )
                .optional()?
        {
            tx.commit()?;
            return Ok((existing, false));
        }
        if let Some(existing) = tx
            .query_row(
                "SELECT * FROM messages WHERE id = ?1",
                params![message.id],
                row_to_message,
            )
            .optional()?
        {
            tx.commit()?;
            return Ok((existing, false));
        }

        tx.execute(
            "INSERT INTO messages (id, conversation_id, role, provider, account_id, source, content, idempotency_key, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                message.id,
                message.conversation_id,
                message.role.as_str(),
                message.provider,
                message.account_id,
                message.source,
                message.content,
                message.idempotency_key,
                message.created_at
            ],
        )?;
        tx.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![message.created_at, message.conversation_id],
        )?;
        let payload = serde_json::json!({ "message": message });
        tx.execute(
            "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
             VALUES (?1, 'message.appended', ?2, ?3, 'pending', ?4, 0, ?5)",
            params![
                iris_common::new_id("evt"),
                message.conversation_id,
                serde_json::to_string(&payload)?,
                format!("message.appended:{}", message.id),
                now_ms()
            ],
        )?;
        tx.commit()?;
        Ok((message.clone(), true))
    }

    /// Insert a message and enqueue `message.appended` only while the target is
    /// the conversation currently shared to MCP. The shared flag is read inside
    /// the same IMMEDIATE transaction as the insert, so unsharing races cannot
    /// admit a new message after the user turned sharing off.
    pub fn append_message_if_shared_with_event(
        &self,
        message: &Message,
    ) -> Result<(Message, bool)> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let active: Option<String> = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'active_conversation_id'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if active.as_deref() != Some(message.conversation_id.as_str()) {
            return Err(crate::DbError::InvalidState(
                "conversation is not currently shared to MCP; nothing was saved".to_string(),
            ));
        }
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM conversations WHERE id = ?1",
                params![message.conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(crate::DbError::InvalidState(
                "shared conversation no longer exists; nothing was saved".to_string(),
            ));
        }

        if let Some(key) = &message.idempotency_key
            && let Some(existing) = tx
                .query_row(
                    "SELECT * FROM messages WHERE idempotency_key = ?1",
                    params![key],
                    row_to_message,
                )
                .optional()?
        {
            if existing.conversation_id != message.conversation_id {
                return Err(crate::DbError::InvalidState(
                    "idempotency key already belongs to another conversation".to_string(),
                ));
            }
            tx.commit()?;
            return Ok((existing, false));
        }

        tx.execute(
            "INSERT INTO messages (id, conversation_id, role, provider, account_id, source, content, idempotency_key, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                message.id,
                message.conversation_id,
                message.role.as_str(),
                message.provider,
                message.account_id,
                message.source,
                message.content,
                message.idempotency_key,
                message.created_at
            ],
        )?;
        tx.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![message.created_at, message.conversation_id],
        )?;
        let payload = serde_json::json!({ "message": message });
        tx.execute(
            "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
             VALUES (?1, 'message.appended', ?2, ?3, 'pending', ?4, 0, ?5)",
            params![
                iris_common::new_id("evt"),
                message.conversation_id,
                serde_json::to_string(&payload)?,
                format!("message.appended:{}", message.id),
                now_ms()
            ],
        )?;
        tx.commit()?;
        Ok((message.clone(), true))
    }

    pub fn find_message_by_idempotency_key(&self, key: &str) -> Result<Option<Message>> {
        let conn = self.lock();
        let message = conn
            .query_row(
                "SELECT * FROM messages WHERE idempotency_key = ?1",
                params![key],
                row_to_message,
            )
            .optional()?;
        Ok(message)
    }

    /// Return messages in chronological order. When `limit` is set, the
    /// newest `limit` messages are returned (still in chronological order).
    pub fn list_messages(
        &self,
        conversation_id: &str,
        limit: Option<usize>,
    ) -> Result<Vec<Message>> {
        let conn = self.lock();
        let mut out = Vec::new();
        match limit {
            Some(limit) => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM (
                        SELECT *, rowid AS _iris_rowid FROM messages
                        WHERE conversation_id = ?1
                        ORDER BY created_at DESC, rowid DESC
                        LIMIT ?2
                     ) ORDER BY created_at ASC, _iris_rowid ASC",
                )?;
                let rows =
                    stmt.query_map(params![conversation_id, limit as i64], row_to_message)?;
                for row in rows {
                    out.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM messages WHERE conversation_id = ?1
                     ORDER BY created_at ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![conversation_id], row_to_message)?;
                for row in rows {
                    out.push(row?);
                }
            }
        }
        Ok(out)
    }

    /// Return one chronological page of messages plus the conversation's total
    /// message count. `from_start = true` pages from the oldest message;
    /// otherwise pages from the newest message (both in chronological order).
    pub fn list_messages_window(
        &self,
        conversation_id: &str,
        limit: usize,
        offset: usize,
        from_start: bool,
    ) -> Result<(Vec<Message>, usize)> {
        let conn = self.lock();
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE conversation_id = ?1",
            params![conversation_id],
            |row| row.get(0),
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let offset = i64::try_from(offset).unwrap_or(i64::MAX);
        let mut out = Vec::new();
        if from_start {
            let mut stmt = conn.prepare(
                "SELECT * FROM messages
                 WHERE conversation_id = ?1
                 ORDER BY created_at ASC, rowid ASC
                 LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![conversation_id, limit, offset], row_to_message)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT * FROM (
                    SELECT *, rowid AS _iris_rowid FROM messages
                    WHERE conversation_id = ?1
                    ORDER BY created_at DESC, rowid DESC
                    LIMIT ?2 OFFSET ?3
                 ) ORDER BY created_at ASC, _iris_rowid ASC",
            )?;
            let rows = stmt.query_map(params![conversation_id, limit, offset], row_to_message)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok((out, usize::try_from(total).unwrap_or(0)))
    }

    /// Case-insensitive substring search across message content, newest first.
    pub fn search_messages(&self, query: &str, limit: usize) -> Result<Vec<Message>> {
        let conn = self.lock();
        let pattern = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));
        let mut stmt = conn.prepare(
            "SELECT * FROM messages
             WHERE content LIKE ?1 ESCAPE '\\'
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], row_to_message)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn set_message_provider(&self, message_id: &str, provider: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE messages SET provider = ?1 WHERE id = ?2",
            params![provider, message_id],
        )?;
        Ok(())
    }
}
