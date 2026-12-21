use iris_common::{ToolExecution, ToolExecutionStatus, now_ms};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::{Database, DbError, Result, conversions::row_to_tool_execution};

impl Database {
    #[allow(clippy::too_many_arguments)]
    pub fn insert_tool_execution(
        &self,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        approval_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
        status: ToolExecutionStatus,
        idempotency_key: Option<&str>,
    ) -> Result<ToolExecution> {
        let execution = ToolExecution {
            id: iris_common::new_id("tool"),
            conversation_id: conversation_id.map(str::to_string),
            message_id: message_id.map(str::to_string),
            approval_id: approval_id.map(str::to_string),
            tool_name: tool_name.to_string(),
            arguments: arguments.clone(),
            result: None,
            status,
            idempotency_key: idempotency_key.map(str::to_string),
            created_at: now_ms(),
            completed_at: None,
        };
        let conn = self.lock();
        conn.execute(
            "INSERT INTO tool_executions (id, conversation_id, message_id, approval_id, tool_name, arguments, result, status, idempotency_key, created_at, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?9, NULL)",
            params![
                execution.id,
                execution.conversation_id,
                execution.message_id,
                execution.approval_id,
                execution.tool_name,
                serde_json::to_string(&execution.arguments)?,
                execution.status.as_str(),
                execution.idempotency_key,
                execution.created_at
            ],
        )?;
        Ok(execution)
    }

    pub fn find_tool_execution_by_idempotency_key(
        &self,
        key: &str,
    ) -> Result<Option<ToolExecution>> {
        let conn = self.lock();
        let execution = conn
            .query_row(
                "SELECT * FROM tool_executions WHERE idempotency_key = ?1",
                params![key],
                row_to_tool_execution,
            )
            .optional()?;
        Ok(execution)
    }

    pub fn find_tool_execution_by_approval(
        &self,
        approval_id: &str,
    ) -> Result<Option<ToolExecution>> {
        let conn = self.lock();
        let execution = conn
            .query_row(
                "SELECT * FROM tool_executions WHERE approval_id = ?1 ORDER BY created_at DESC LIMIT 1",
                params![approval_id],
                row_to_tool_execution,
            )
            .optional()?;
        Ok(execution)
    }

    pub fn update_tool_execution(
        &self,
        id: &str,
        status: ToolExecutionStatus,
        result: Option<&Value>,
    ) -> Result<ToolExecution> {
        let conn = self.lock();
        let result_raw = result.map(serde_json::to_string).transpose()?;
        let completed_at = match status {
            ToolExecutionStatus::PendingApproval | ToolExecutionStatus::Running => None,
            _ => Some(now_ms()),
        };
        let changed = conn.execute(
            "UPDATE tool_executions SET status = ?1, result = ?2, completed_at = ?3 WHERE id = ?4",
            params![status.as_str(), result_raw, completed_at, id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("tool execution {id}")));
        }
        drop(conn);
        self.require_tool_execution(id)
    }

    pub fn get_tool_execution(&self, id: &str) -> Result<Option<ToolExecution>> {
        let conn = self.lock();
        let execution = conn
            .query_row(
                "SELECT * FROM tool_executions WHERE id = ?1",
                params![id],
                row_to_tool_execution,
            )
            .optional()?;
        Ok(execution)
    }

    pub fn require_tool_execution(&self, id: &str) -> Result<ToolExecution> {
        self.get_tool_execution(id)?
            .ok_or_else(|| DbError::NotFound(format!("tool execution {id}")))
    }

    pub fn list_tool_executions(
        &self,
        conversation_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ToolExecution>> {
        let conn = self.lock();
        let mut out = Vec::new();
        match conversation_id {
            Some(conv) => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM tool_executions WHERE conversation_id = ?1
                     ORDER BY created_at DESC, rowid DESC LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![conv, limit as i64], row_to_tool_execution)?;
                for row in rows {
                    out.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM tool_executions ORDER BY created_at DESC, rowid DESC LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![limit as i64], row_to_tool_execution)?;
                for row in rows {
                    out.push(row?);
                }
            }
        }
        Ok(out)
    }
}
