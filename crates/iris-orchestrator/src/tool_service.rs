use std::path::PathBuf;

use anyhow::{Result, anyhow, bail};
use iris_common::{
    Approval, ApprovalStatus, BrowserConfig, DesktopConfig, ToolExecution, ToolExecutionStatus,
};
use iris_database::Database;
use iris_permissions::{Decision, PermissionManager};
use iris_tools::{ToolContext, ToolDescriptor, ToolRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRequestResult {
    /// `pending_approval`, `running`, `success`, `error`, or `denied`.
    pub status: String,
    pub execution: ToolExecution,
    pub approval: Option<Approval>,
}

impl ToolRequestResult {
    fn from_execution(execution: ToolExecution, approval: Option<Approval>) -> Self {
        Self {
            status: execution.status.as_str().to_string(),
            execution,
            approval,
        }
    }
}

/// Requests execution, applies the shared permission policy, records an audit
/// trail, and runs tools after approval. Used identically by UI, MCP, agents.
#[derive(Clone)]
pub struct ToolService {
    db: Database,
    tools: ToolRegistry,
    permissions: PermissionManager,
    browser: BrowserConfig,
    desktop: DesktopConfig,
    data_dir: PathBuf,
}

impl ToolService {
    pub fn new(
        db: Database,
        tools: ToolRegistry,
        permissions: PermissionManager,
        browser: BrowserConfig,
        desktop: DesktopConfig,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            db,
            tools,
            permissions,
            browser,
            desktop,
            data_dir,
        }
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    pub fn permissions(&self) -> &PermissionManager {
        &self.permissions
    }

    pub fn descriptors(&self) -> Vec<ToolDescriptor> {
        self.tools.descriptors()
    }

    pub fn list_executions(
        &self,
        conversation_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ToolExecution>> {
        Ok(self.db.list_tool_executions(conversation_id, limit)?)
    }

    pub fn get_execution(&self, id: &str) -> Result<Option<ToolExecution>> {
        Ok(self.db.get_tool_execution(id)?)
    }

    pub fn pending_approvals(&self) -> Result<Vec<Approval>> {
        Ok(self.db.list_approvals(Some(ApprovalStatus::Pending))?)
    }

    pub async fn request_execution(
        &self,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
    ) -> Result<ToolRequestResult> {
        self.request_execution_idempotent(conversation_id, message_id, tool_name, arguments, None)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn request_execution_idempotent(
        &self,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
        idempotency_key: Option<&str>,
    ) -> Result<ToolRequestResult> {
        if let Some(key) = idempotency_key
            && let Some(existing) = self.db.find_tool_execution_by_idempotency_key(key)?
        {
            let approval = match &existing.approval_id {
                Some(id) => self.db.get_approval(id)?,
                None => None,
            };
            return Ok(ToolRequestResult::from_execution(existing, approval));
        }
        let descriptor = self
            .tools
            .descriptor(tool_name)
            .ok_or_else(|| anyhow!("unknown tool: {tool_name}"))?;
        if let Some(conv) = conversation_id {
            self.db.require_conversation(conv)?;
        }
        match self.permissions.evaluate(descriptor.category) {
            Decision::Denied => {
                let exec = self.db.insert_tool_execution(
                    conversation_id,
                    message_id,
                    None,
                    tool_name,
                    arguments,
                    ToolExecutionStatus::Denied,
                    idempotency_key,
                )?;
                let exec = self.db.update_tool_execution(
                    &exec.id,
                    ToolExecutionStatus::Denied,
                    Some(&json!({
                        "error": "denied by permission policy",
                        "category": descriptor.category.policy_key(),
                    })),
                )?;
                self.emit_tool_event(&exec)?;
                Ok(ToolRequestResult::from_execution(exec, None))
            }
            Decision::NeedsApproval => {
                let approval = self.db.create_approval(
                    conversation_id,
                    tool_name,
                    arguments,
                    descriptor.category.policy_key(),
                )?;
                let exec = self.db.insert_tool_execution(
                    conversation_id,
                    message_id,
                    Some(&approval.id),
                    tool_name,
                    arguments,
                    ToolExecutionStatus::PendingApproval,
                    idempotency_key,
                )?;
                let exec = self.db.update_tool_execution(
                    &exec.id,
                    ToolExecutionStatus::PendingApproval,
                    Some(&json!({
                        "approval_id": approval.id,
                        "category": descriptor.category.policy_key(),
                        "risk": descriptor.risk.as_str(),
                    })),
                )?;
                self.emit_approval_event(&exec, &approval)?;
                Ok(ToolRequestResult::from_execution(exec, Some(approval)))
            }
            Decision::Allowed => {
                let exec = self.db.insert_tool_execution(
                    conversation_id,
                    message_id,
                    None,
                    tool_name,
                    arguments,
                    ToolExecutionStatus::Running,
                    idempotency_key,
                )?;
                self.run_registered(exec).await
            }
        }
    }

    /// Approve or deny a pending approval and execute/reject accordingly.
    pub async fn decide_approval(
        &self,
        approval_id: &str,
        approve: bool,
        note: Option<&str>,
    ) -> Result<ToolRequestResult> {
        let current = self
            .db
            .get_approval(approval_id)?
            .ok_or_else(|| anyhow!("approval not found: {approval_id}"))?;
        if current.status != ApprovalStatus::Pending {
            bail!(
                "approval {approval_id} is already {}",
                current.status.as_str()
            );
        }
        let decided = self.db.decide_approval(
            approval_id,
            if approve {
                ApprovalStatus::Approved
            } else {
                ApprovalStatus::Denied
            },
            note,
        )?;
        let exec = self
            .db
            .find_tool_execution_by_approval(approval_id)?
            .ok_or_else(|| anyhow!("tool execution for approval {approval_id} not found"))?;
        if approve {
            let mut result = self.run_registered(exec).await?;
            result.approval = Some(decided);
            Ok(result)
        } else {
            let exec = self.db.update_tool_execution(
                &exec.id,
                ToolExecutionStatus::Denied,
                Some(&json!({ "error": "denied by user", "note": note })),
            )?;
            self.emit_tool_event(&exec)?;
            Ok(ToolRequestResult::from_execution(exec, Some(decided)))
        }
    }

    async fn run_registered(&self, exec: ToolExecution) -> Result<ToolRequestResult> {
        let running =
            self.db
                .update_tool_execution(&exec.id, ToolExecutionStatus::Running, None)?;
        let ctx = ToolContext {
            permissions: self.permissions.clone(),
            browser: self.browser.clone(),
            desktop: self.desktop.clone(),
            data_dir: self.data_dir.clone(),
        };
        let result = self
            .tools
            .execute(&running.tool_name, &ctx, &running.arguments)
            .await;
        let finished = match result {
            Ok(value) => self.db.update_tool_execution(
                &running.id,
                ToolExecutionStatus::Success,
                Some(&value),
            )?,
            Err(err) => self.db.update_tool_execution(
                &running.id,
                ToolExecutionStatus::Error,
                Some(&json!({ "error": err.to_string() })),
            )?,
        };
        self.emit_tool_event(&finished)?;
        Ok(ToolRequestResult::from_execution(finished, None))
    }

    fn emit_tool_event(&self, execution: &ToolExecution) -> Result<()> {
        let conv = execution.conversation_id.as_deref().unwrap_or("");
        let payload = json!({ "execution": execution });
        self.db.enqueue_event(
            "tool.executed",
            conv,
            &payload,
            &format!("tool.executed:{}", execution.id),
        )?;
        Ok(())
    }

    fn emit_approval_event(&self, execution: &ToolExecution, approval: &Approval) -> Result<()> {
        let conv = execution.conversation_id.as_deref().unwrap_or("");
        let payload = json!({ "execution": execution, "approval": approval });
        self.db.enqueue_event(
            "tool.approval_requested",
            conv,
            &payload,
            &format!("tool.approval_requested:{}", approval.id),
        )?;
        Ok(())
    }
}
