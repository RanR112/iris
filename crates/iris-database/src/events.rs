use iris_common::{BridgeEvent, EventStatus, now_ms};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::{Database, Result, conversions::row_to_event};

impl Database {
    pub fn enqueue_event(
        &self,
        event_type: &str,
        conversation_id: &str,
        payload: &Value,
        idempotency_key: &str,
    ) -> Result<(BridgeEvent, bool)> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(existing) = tx
            .query_row(
                "SELECT * FROM bridge_events WHERE idempotency_key = ?1",
                params![idempotency_key],
                row_to_event,
            )
            .optional()?
        {
            tx.commit()?;
            return Ok((existing, false));
        }
        let event = BridgeEvent {
            id: iris_common::new_id("evt"),
            event_type: event_type.to_string(),
            conversation_id: conversation_id.to_string(),
            payload: payload.clone(),
            status: EventStatus::Pending,
            idempotency_key: idempotency_key.to_string(),
            attempts: 0,
            last_error: None,
            created_at: now_ms(),
            processed_at: None,
        };
        tx.execute(
            "INSERT INTO bridge_events (id, event_type, conversation_id, payload, status, idempotency_key, attempts, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event.id,
                event.event_type,
                event.conversation_id,
                serde_json::to_string(&event.payload)?,
                event.status.as_str(),
                event.idempotency_key,
                event.attempts,
                event.created_at
            ],
        )?;
        tx.commit()?;
        Ok((event, true))
    }

    pub fn find_event_by_idempotency_key(
        &self,
        idempotency_key: &str,
    ) -> Result<Option<BridgeEvent>> {
        let conn = self.lock();
        let event = conn
            .query_row(
                "SELECT * FROM bridge_events WHERE idempotency_key = ?1",
                params![idempotency_key],
                row_to_event,
            )
            .optional()?;
        Ok(event)
    }

    pub fn get_event(&self, id: &str) -> Result<Option<BridgeEvent>> {
        let conn = self.lock();
        let event = conn
            .query_row(
                "SELECT * FROM bridge_events WHERE id = ?1",
                params![id],
                row_to_event,
            )
            .optional()?;
        Ok(event)
    }

    pub fn pending_events(&self, limit: usize) -> Result<Vec<BridgeEvent>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM bridge_events WHERE status = 'pending'
             ORDER BY created_at ASC, rowid ASC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_event)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Atomically move pending events to `processing` and increment attempts.
    pub fn claim_pending_events(&self, limit: usize) -> Result<Vec<BridgeEvent>> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let events: Vec<BridgeEvent> = {
            let mut stmt = tx.prepare(
                "SELECT * FROM bridge_events WHERE status = 'pending'
                 ORDER BY created_at ASC, rowid ASC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit as i64], row_to_event)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        for event in &events {
            tx.execute(
                "UPDATE bridge_events SET status = 'processing', attempts = attempts + 1
                 WHERE id = ?1 AND status = 'pending'",
                params![event.id],
            )?;
        }
        let mut claimed = Vec::new();
        for event in events {
            let updated = tx.query_row(
                "SELECT * FROM bridge_events WHERE id = ?1",
                params![event.id],
                row_to_event,
            )?;
            claimed.push(updated);
        }
        tx.commit()?;
        Ok(claimed)
    }

    pub fn complete_event(&self, id: &str) -> Result<()> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE bridge_events SET status = 'completed', processed_at = ?1, last_error = NULL
             WHERE id = ?2",
            params![now_ms(), id],
        )?;
        if changed == 0 {
            return Err(crate::DbError::NotFound(format!("event {id}")));
        }
        Ok(())
    }

    pub fn fail_event(&self, id: &str, error: &str) -> Result<()> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE bridge_events SET status = 'failed', last_error = ?1 WHERE id = ?2",
            params![error, id],
        )?;
        if changed == 0 {
            return Err(crate::DbError::NotFound(format!("event {id}")));
        }
        Ok(())
    }

    /// Reset failed events with remaining retry budget back to `pending`.
    pub fn retry_failed_events(&self, max_attempts: i64) -> Result<usize> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE bridge_events SET status = 'pending'
             WHERE status = 'failed' AND attempts < ?1",
            params![max_attempts],
        )?;
        Ok(changed)
    }

    /// Startup recovery: events left `processing` by a crashed process are
    /// eligible to be claimed again.
    pub fn requeue_processing_events(&self) -> Result<usize> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE bridge_events SET status = 'pending' WHERE status = 'processing'",
            [],
        )?;
        Ok(changed)
    }

    pub fn list_events(&self, limit: usize) -> Result<Vec<BridgeEvent>> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT * FROM bridge_events ORDER BY created_at DESC, rowid DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], row_to_event)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn event_counts(&self) -> Result<Vec<(String, i64)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT status, COUNT(*) FROM bridge_events GROUP BY status ORDER BY status",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}
