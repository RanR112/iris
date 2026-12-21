use iris_common::{Approval, ApprovalStatus, now_ms};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::{Database, DbError, Result, conversions::row_to_approval};

impl Database {
    pub fn create_approval(
        &self,
        conversation_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
        scope: &str,
    ) -> Result<Approval> {
        let approval = Approval {
            id: iris_common::new_id("apr"),
            conversation_id: conversation_id.map(str::to_string),
            tool_name: tool_name.to_string(),
            arguments: arguments.clone(),
            scope: scope.to_string(),
            status: ApprovalStatus::Pending,
            decision_note: None,
            created_at: now_ms(),
            decided_at: None,
        };
        let conn = self.lock();
        conn.execute(
            "INSERT INTO approvals (id, conversation_id, tool_name, arguments, scope, status, decision_note, created_at, decided_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, NULL)",
            params![
                approval.id,
                approval.conversation_id,
                approval.tool_name,
                serde_json::to_string(&approval.arguments)?,
                approval.scope,
                approval.status.as_str(),
                approval.created_at
            ],
        )?;
        Ok(approval)
    }

    pub fn get_approval(&self, id: &str) -> Result<Option<Approval>> {
        let conn = self.lock();
        let approval = conn
            .query_row(
                "SELECT * FROM approvals WHERE id = ?1",
                params![id],
                row_to_approval,
            )
            .optional()?;
        Ok(approval)
    }

    pub fn list_approvals(&self, status: Option<ApprovalStatus>) -> Result<Vec<Approval>> {
        let conn = self.lock();
        let mut out = Vec::new();
        match status {
            Some(status) => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM approvals WHERE status = ?1 ORDER BY created_at ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![status.as_str()], row_to_approval)?;
                for row in rows {
                    out.push(row?);
                }
            }
            None => {
                let mut stmt =
                    conn.prepare("SELECT * FROM approvals ORDER BY created_at DESC, rowid DESC")?;
                let rows = stmt.query_map([], row_to_approval)?;
                for row in rows {
                    out.push(row?);
                }
            }
        }
        Ok(out)
    }

    /// Approve or deny a pending approval. Returns the updated approval.
    pub fn decide_approval(
        &self,
        id: &str,
        status: ApprovalStatus,
        note: Option<&str>,
    ) -> Result<Approval> {
        if status == ApprovalStatus::Pending {
            return Err(DbError::InvalidState(
                "cannot decide an approval back to pending".to_string(),
            ));
        }
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current = tx
            .query_row(
                "SELECT * FROM approvals WHERE id = ?1",
                params![id],
                row_to_approval,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("approval {id}")))?;
        if current.status != ApprovalStatus::Pending {
            return Err(DbError::InvalidState(format!(
                "approval {id} already {}",
                current.status.as_str()
            )));
        }
        tx.execute(
            "UPDATE approvals SET status = ?1, decision_note = ?2, decided_at = ?3 WHERE id = ?4",
            params![status.as_str(), note, now_ms(), id],
        )?;
        let updated = tx.query_row(
            "SELECT * FROM approvals WHERE id = ?1",
            params![id],
            row_to_approval,
        )?;
        tx.commit()?;
        Ok(updated)
    }
}
