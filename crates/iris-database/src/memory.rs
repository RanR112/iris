use iris_common::{MemoryItem, MemoryScope, now_ms};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::{Database, Result, conversions::row_to_memory};

impl Database {
    /// Insert or update a memory item identified by (scope, conversation_id, key).
    pub fn upsert_memory(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: &str,
        content: &str,
        metadata: &Value,
    ) -> Result<MemoryItem> {
        if scope == MemoryScope::Conversation && conversation_id.unwrap_or("").is_empty() {
            return Err(crate::DbError::InvalidState(
                "conversation memory requires conversation_id".to_string(),
            ));
        }
        let conv = match scope {
            MemoryScope::Global => "",
            MemoryScope::Conversation => conversation_id.unwrap_or(""),
        };
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let now = now_ms();
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM memory_items WHERE scope = ?1 AND conversation_id = ?2 AND key = ?3",
                params![scope.as_str(), conv, key],
                |row| row.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE memory_items SET content = ?1, metadata = ?2, updated_at = ?3 WHERE id = ?4",
                    params![content, serde_json::to_string(metadata)?, now, id],
                )?;
                id
            }
            None => {
                let id = iris_common::new_id("mem");
                tx.execute(
                    "INSERT INTO memory_items (id, scope, conversation_id, key, content, metadata, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, scope.as_str(), conv, key, content, serde_json::to_string(metadata)?, now],
                )?;
                id
            }
        };
        let item = tx.query_row(
            "SELECT * FROM memory_items WHERE id = ?1",
            params![id],
            row_to_memory,
        )?;
        tx.commit()?;
        Ok(item)
    }

    pub fn get_memory_item(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: &str,
    ) -> Result<Option<MemoryItem>> {
        let conv = match scope {
            MemoryScope::Global => "",
            MemoryScope::Conversation => conversation_id.unwrap_or(""),
        };
        let conn = self.lock();
        let item = conn
            .query_row(
                "SELECT * FROM memory_items WHERE scope = ?1 AND conversation_id = ?2 AND key = ?3",
                params![scope.as_str(), conv, key],
                row_to_memory,
            )
            .optional()?;
        Ok(item)
    }

    pub fn list_memory(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
    ) -> Result<Vec<MemoryItem>> {
        let conv = match scope {
            MemoryScope::Global => "",
            MemoryScope::Conversation => conversation_id.unwrap_or(""),
        };
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM memory_items WHERE scope = ?1 AND conversation_id = ?2
             ORDER BY updated_at DESC, key ASC",
        )?;
        let rows = stmt.query_map(params![scope.as_str(), conv], row_to_memory)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Global memory plus conversation memory for one conversation.
    pub fn list_all_memory_for(&self, conversation_id: Option<&str>) -> Result<Vec<MemoryItem>> {
        let conv = conversation_id.unwrap_or("");
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM memory_items
             WHERE scope = 'global' OR (scope = 'conversation' AND conversation_id = ?1)
             ORDER BY scope ASC, updated_at DESC, key ASC",
        )?;
        let rows = stmt.query_map(params![conv], row_to_memory)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_memory(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM memory_items WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    /// Search memory across global and all conversation scopes.
    pub fn search_all_memory(&self, query: &str, limit: usize) -> Result<Vec<MemoryItem>> {
        let escaped = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM memory_items
             WHERE key LIKE ?1 ESCAPE '\\' OR content LIKE ?1 ESCAPE '\\'
             ORDER BY updated_at DESC, key ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], row_to_memory)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Naive relevance retrieval: tokenizes the query and matches key/content.
    /// Used by the context builder instead of injecting every memory item.
    pub fn search_memory(
        &self,
        conversation_id: Option<&str>,
        tokens: &[String],
        limit: usize,
    ) -> Result<Vec<MemoryItem>> {
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let conv = conversation_id.unwrap_or("");
        let mut clauses = Vec::new();
        let mut args: Vec<String> = vec![conv.to_string()];
        for (i, token) in tokens.iter().enumerate() {
            let idx = i + 2;
            clauses.push(format!(
                "(key LIKE ?{idx} ESCAPE '\\' OR content LIKE ?{idx} ESCAPE '\\')"
            ));
            let escaped = token
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            args.push(format!("%{escaped}%"));
        }
        let sql = format!(
            "SELECT * FROM memory_items
             WHERE (scope = 'global' OR (scope = 'conversation' AND conversation_id = ?1))
               AND ({})
             ORDER BY updated_at DESC LIMIT {}",
            clauses.join(" OR "),
            limit
        );
        let conn = self.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), row_to_memory)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}
