//! Iris Core facade: single application service entry point shared by the
//! desktop UI, Iris Bridge, and the MCP server.

use std::path::PathBuf;

use anyhow::Result;
use iris_common::{
    Approval, BridgeEvent, Conversation, ConversationLink, EventStatus, IrisConfig, IrisPaths,
    MemoryItem, MemoryScope, Message, PermissionAction, ProviderDescriptor, Role, ToolExecution,
    load_config, paths, save_config,
};
use iris_database::Database;
use iris_memory::MemoryService;
use iris_orchestrator::{
    ContextBuilder, ConversationContext, ConversationService, NewMessage, SearchHit, ToolService,
};
use iris_permissions::PermissionManager;
use iris_providers::{ProviderRegistry, ProviderResponse};
use iris_tools::{ToolDescriptor, ToolRegistry};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use iris_orchestrator::ToolRequestResult;

pub const DEFAULT_CONVERSATION_TITLE: &str = "New chat";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInfo {
    pub descriptor: ToolDescriptor,
    pub policy: PermissionAction,
    /// `allowed`, `needs_approval`, or `denied`.
    pub decision: String,
}

#[derive(Debug, Clone)]
pub struct SendMessageOutcome {
    pub user_message: Message,
    pub assistant_message: Message,
    pub response: ProviderResponse,
}

#[derive(Clone)]
pub struct IrisCore {
    config: IrisConfig,
    paths: IrisPaths,
    db: Database,
    memory: MemoryService,
    conversations: ConversationService,
    context_builder: ContextBuilder,
    providers: ProviderRegistry,
    tools: ToolService,
}

impl IrisCore {
    /// Open Iris using the standard data directory or `IRIS_DATA_DIR`.
    pub fn init() -> Result<Self> {
        Self::open_at(paths())
    }

    /// Open Iris at explicit paths, creating default config on first run.
    pub fn open_at(paths: IrisPaths) -> Result<Self> {
        let config = load_config(&paths)?;
        Self::build(paths, config)
    }

    /// Open Iris with an explicit in-memory config (does not read config file).
    pub fn open_with_config(paths: IrisPaths, config: IrisConfig) -> Result<Self> {
        Self::build(paths, config)
    }

    fn build(paths: IrisPaths, config: IrisConfig) -> Result<Self> {
        iris_common::ensure_workspace_roots(&config)?;
        let db = Database::open(&paths.db_path)?;
        let memory = MemoryService::new(db.clone());
        let conversations = ConversationService::new(db.clone(), memory.clone());
        let context_builder = ContextBuilder::new(db.clone(), memory.clone());
        let permissions = PermissionManager::from_config(&config)
            .map_err(|e| anyhow::anyhow!("permission/workspace setup failed: {e}"))?;
        let tools = ToolService::new(db.clone(), ToolRegistry::builtin(), permissions);
        let providers = ProviderRegistry::from_config(&config.providers);
        for d in providers.descriptors() {
            db.upsert_provider(&d.id, &d.name, &d.kind, &d.status, &d.capabilities)?;
        }
        Ok(Self {
            config,
            paths,
            db,
            memory,
            conversations,
            context_builder,
            providers,
            tools,
        })
    }

    pub fn paths(&self) -> &IrisPaths {
        &self.paths
    }

    pub fn config(&self) -> &IrisConfig {
        &self.config
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.paths.data_dir
    }

    /// Persist and apply a new configuration (workspace roots, permissions,
    /// provider commands). Existing database data is kept.
    pub fn apply_config(&mut self, config: IrisConfig) -> Result<()> {
        iris_common::ensure_workspace_roots(&config)?;
        let permissions = PermissionManager::from_config(&config)
            .map_err(|e| anyhow::anyhow!("permission/workspace setup failed: {e}"))?;
        save_config(&self.paths, &config)?;
        self.tools = ToolService::new(self.db.clone(), ToolRegistry::builtin(), permissions);
        self.providers = ProviderRegistry::from_config(&config.providers);
        for d in self.providers.descriptors() {
            self.db
                .upsert_provider(&d.id, &d.name, &d.kind, &d.status, &d.capabilities)?;
        }
        self.config = config;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Conversations & messages
    // -----------------------------------------------------------------------

    pub fn list_conversations(&self, limit: usize) -> Result<Vec<Conversation>> {
        self.conversations.list_conversations(limit)
    }

    pub fn get_conversation(&self, id: &str) -> Result<Conversation> {
        self.conversations.get_conversation(id)
    }

    pub fn create_conversation(&self, title: &str, source: &str) -> Result<Conversation> {
        let title = if title.trim().is_empty() {
            DEFAULT_CONVERSATION_TITLE
        } else {
            title.trim()
        };
        self.conversations.create_conversation(title, source)
    }

    pub fn create_shared_conversation(
        &self,
        title: &str,
        source: &str,
        initial_content: Option<&str>,
        initial_provider: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<(Conversation, bool)> {
        self.conversations.create_shared_conversation(
            title,
            source,
            initial_content,
            initial_provider,
            idempotency_key,
        )
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> Result<Conversation> {
        self.conversations.rename_conversation(id, title)
    }

    pub fn set_active_conversation(&self, id: &str) -> Result<()> {
        self.conversations.set_active_conversation(id)
    }

    pub fn active_conversation(&self) -> Result<Option<Conversation>> {
        self.conversations.active_conversation()
    }

    /// Stop sharing any conversation via `get_active_conversation`.
    pub fn clear_active_conversation(&self) -> Result<()> {
        Ok(self.db.set_setting("active_conversation_id", "")?)
    }

    pub fn messages(&self, conversation_id: &str, limit: Option<usize>) -> Result<Vec<Message>> {
        self.conversations.messages(conversation_id, limit)
    }

    pub fn append_message(&self, new: NewMessage<'_>) -> Result<(Message, bool)> {
        self.conversations.append_message(new)
    }

    pub fn link_conversation(
        &self,
        conversation_id: &str,
        external_client: &str,
        external_reference: &str,
    ) -> Result<(ConversationLink, bool)> {
        self.conversations
            .link_conversation(conversation_id, external_client, external_reference)
    }

    pub fn update_conversation_summary(
        &self,
        conversation_id: &str,
        summary: &str,
    ) -> Result<Conversation> {
        self.conversations.update_summary(conversation_id, summary)
    }

    pub fn conversation_context(
        &self,
        conversation_id: &str,
        message_limit: usize,
    ) -> Result<ConversationContext> {
        self.conversations.context(conversation_id, message_limit)
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.conversations.search_history(query, limit)
    }

    // -----------------------------------------------------------------------
    // Chat / provider orchestration
    // -----------------------------------------------------------------------

    pub fn provider_descriptors(&self) -> Vec<ProviderDescriptor> {
        self.providers.descriptors()
    }

    pub fn default_provider(&self) -> String {
        if self.config.active_provider.trim().is_empty() {
            "iris-echo".to_string()
        } else {
            self.config.active_provider.clone()
        }
    }

    /// Send a user message and get a normalized assistant response. Context is
    /// assembled explicitly from history, summary, and relevant memory.
    pub async fn send_message(
        &self,
        conversation_id: &str,
        provider_id: &str,
        content: &str,
        model: Option<String>,
    ) -> Result<SendMessageOutcome> {
        let provider = self
            .providers
            .get(provider_id)
            .ok_or_else(|| anyhow::anyhow!("provider tidak dikenal: {provider_id}"))?;
        let conversation = self.conversations.get_conversation(conversation_id)?;

        let (user_message, _) = self.conversations.append_message(NewMessage {
            conversation_id,
            role: Role::User,
            content,
            provider: Some(provider_id),
            account_id: None,
            source: "harness",
            idempotency_key: None,
        })?;

        if conversation.messages_all_default_title() {
            let title: String = content.trim().chars().take(48).collect();
            if !title.is_empty() {
                let _ = self
                    .conversations
                    .rename_conversation(conversation_id, &title);
            }
        }

        let mut request = self.context_builder.build_request(
            conversation_id,
            self.tools.permissions().primary_root().map(PathBuf::from),
        )?;
        request.model = model;

        let response = provider.send(request).await?;

        let (assistant_message, _) = self.conversations.append_message(NewMessage {
            conversation_id,
            role: Role::Assistant,
            content: &response.content,
            provider: Some(provider_id),
            account_id: None,
            source: "provider",
            idempotency_key: None,
        })?;

        Ok(SendMessageOutcome {
            user_message,
            assistant_message,
            response,
        })
    }

    // -----------------------------------------------------------------------
    // Memory
    // -----------------------------------------------------------------------

    pub fn get_memory(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: Option<&str>,
    ) -> Result<Vec<MemoryItem>> {
        Ok(self.memory.get(scope, conversation_id, key)?)
    }

    pub fn get_all_memory_for(&self, conversation_id: &str) -> Result<Vec<MemoryItem>> {
        Ok(self.memory.get_all_for(conversation_id)?)
    }

    pub fn update_memory(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: &str,
        content: &str,
        metadata: &Value,
    ) -> Result<MemoryItem> {
        self.conversations
            .update_memory(scope, conversation_id, key, content, metadata)
    }

    // -----------------------------------------------------------------------
    // Tools & approvals
    // -----------------------------------------------------------------------

    pub fn list_tools(&self) -> Vec<ToolInfo> {
        let permissions = self.tools.permissions();
        self.tools
            .descriptors()
            .into_iter()
            .map(|descriptor| {
                let policy = permissions.policy(descriptor.category);
                let decision = match permissions.evaluate(descriptor.category) {
                    iris_permissions::Decision::Allowed => "allowed",
                    iris_permissions::Decision::NeedsApproval => "needs_approval",
                    iris_permissions::Decision::Denied => "denied",
                };
                ToolInfo {
                    descriptor,
                    policy,
                    decision: decision.to_string(),
                }
            })
            .collect()
    }

    pub fn workspace_roots(&self) -> Vec<PathBuf> {
        self.tools.permissions().workspace_roots().to_vec()
    }

    pub async fn request_tool_execution(
        &self,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
    ) -> Result<ToolRequestResult> {
        self.request_tool_execution_idempotent(
            conversation_id,
            message_id,
            tool_name,
            arguments,
            None,
        )
        .await
    }

    pub async fn request_tool_execution_idempotent(
        &self,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        tool_name: &str,
        arguments: &Value,
        idempotency_key: Option<&str>,
    ) -> Result<ToolRequestResult> {
        self.tools
            .request_execution_idempotent(
                conversation_id,
                message_id,
                tool_name,
                arguments,
                idempotency_key,
            )
            .await
    }

    pub async fn decide_approval(
        &self,
        approval_id: &str,
        approve: bool,
        note: Option<&str>,
    ) -> Result<ToolRequestResult> {
        self.tools.decide_approval(approval_id, approve, note).await
    }

    pub fn pending_approvals(&self) -> Result<Vec<Approval>> {
        self.tools.pending_approvals()
    }

    pub fn get_tool_execution(&self, id: &str) -> Result<Option<ToolExecution>> {
        self.tools.get_execution(id)
    }

    pub fn list_tool_executions(
        &self,
        conversation_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ToolExecution>> {
        self.tools.list_executions(conversation_id, limit)
    }

    // -----------------------------------------------------------------------
    // Event queue helpers
    // -----------------------------------------------------------------------

    /// Startup recovery: processing events left by a crashed consumer go back
    /// to pending so they are delivered again.
    pub fn recover_events(&self) -> Result<usize> {
        Ok(self.db.requeue_processing_events()?)
    }

    /// Claim pending events for UI/consumer processing.
    pub fn claim_events(&self, limit: usize) -> Result<Vec<BridgeEvent>> {
        Ok(self.db.claim_pending_events(limit)?)
    }

    pub fn complete_event(&self, id: &str) -> Result<()> {
        self.conversations.complete_event(id)
    }

    pub fn fail_event(&self, id: &str, error: &str) -> Result<()> {
        self.conversations.fail_event(id, error)
    }

    pub fn pending_event_count(&self) -> Result<i64> {
        let counts = self.db.event_counts()?;
        Ok(counts
            .into_iter()
            .find(|(status, _)| status == EventStatus::Pending.as_str())
            .map(|(_, count)| count)
            .unwrap_or(0))
    }

    pub fn event_counts(&self) -> Result<Vec<(String, i64)>> {
        Ok(self.db.event_counts()?)
    }
}

trait ConversationTitleExt {
    fn messages_all_default_title(&self) -> bool;
}

impl ConversationTitleExt for Conversation {
    fn messages_all_default_title(&self) -> bool {
        self.title.trim().is_empty() || self.title == DEFAULT_CONVERSATION_TITLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iris_common::{PermissionConfig, WorkspaceConfig};
    use serde_json::json;

    fn temp_paths() -> IrisPaths {
        let dir = std::env::temp_dir().join(format!("iris_core_{}", iris_common::new_id("t")));
        IrisPaths {
            data_dir: dir.clone(),
            config_path: dir.join("config.toml"),
            db_path: dir.join("iris.db"),
            default_workspace: dir.join("workspace"),
        }
    }

    fn open_core() -> IrisCore {
        let paths = temp_paths();
        let config = iris_common::default_config(&paths);
        IrisCore::open_with_config(paths, config).unwrap()
    }

    #[tokio::test]
    async fn chat_roundtrip_and_explicit_context() {
        let core = open_core();
        let conv = core.create_conversation("", "harness").unwrap();
        assert_eq!(conv.title, DEFAULT_CONVERSATION_TITLE);
        let outcome = core
            .send_message(&conv.id, "iris-echo", "Halo Iris, tolong cek context", None)
            .await
            .unwrap();
        assert_eq!(outcome.user_message.role, Role::User);
        assert_eq!(outcome.assistant_message.role, Role::Assistant);
        assert!(outcome.response.content.contains("Halo Iris"));
        let conv = core.get_conversation(&conv.id).unwrap();
        assert!(conv.title.starts_with("Halo Iris"));
        let msgs = core.messages(&conv.id, None).unwrap();
        assert_eq!(msgs.len(), 2);
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn tool_policy_allows_reads_and_queues_approval_for_writes() {
        let core = open_core();
        let conv = core.create_conversation("Tool test", "harness").unwrap();
        let write_args = json!({ "path": "hello.txt", "content": "world" });
        let write = core
            .request_tool_execution(Some(&conv.id), None, "fs.write_file", &write_args)
            .await
            .unwrap();
        assert_eq!(write.status, "pending_approval");
        let approval = write.approval.clone().unwrap();
        let decided = core
            .decide_approval(&approval.id, true, Some("test"))
            .await
            .unwrap();
        assert_eq!(decided.status, "success");
        let read = core
            .request_tool_execution(
                Some(&conv.id),
                None,
                "fs.read_file",
                &json!({ "path": "hello.txt" }),
            )
            .await
            .unwrap();
        assert_eq!(read.status, "success");
        assert_eq!(read.execution.result.unwrap()["content"], "world");

        let denied = core
            .request_tool_execution(
                Some(&conv.id),
                None,
                "terminal.run_powershell",
                &json!({ "command": "echo hi" }),
            )
            .await
            .unwrap();
        assert_eq!(denied.status, "pending_approval");
        let decided = core
            .decide_approval(&denied.approval.unwrap().id, false, Some("nope"))
            .await
            .unwrap();
        assert_eq!(decided.status, "denied");
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn events_are_claimed_and_completed_and_retries_are_idempotent() {
        let core = open_core();
        let (conv, created) = core
            .create_shared_conversation(
                "Shared",
                "mcp",
                Some("hello from claude"),
                Some("claude"),
                Some("retry-key-1"),
            )
            .unwrap();
        assert!(created);
        let (conv2, created2) = core
            .create_shared_conversation(
                "Shared",
                "mcp",
                Some("hello from claude"),
                Some("claude"),
                Some("retry-key-1"),
            )
            .unwrap();
        assert!(!created2);
        assert_eq!(conv.id, conv2.id);
        let events = core.claim_events(10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "conversation.created");
        core.complete_event(&events[0].id).unwrap();
        assert!(core.claim_events(10).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[test]
    fn config_apply_can_change_permissions() {
        let mut core = open_core();
        let mut config = core.config().clone();
        config.permissions = PermissionConfig {
            filesystem_write: PermissionAction::Allow,
            ..config.permissions
        };
        config.workspace = WorkspaceConfig {
            roots: vec![core.paths().default_workspace.to_string_lossy().to_string()],
        };
        core.apply_config(config).unwrap();
        let tools = core.list_tools();
        let write = tools
            .iter()
            .find(|t| t.descriptor.name == "fs.write_file")
            .unwrap();
        assert_eq!(write.decision, "allowed");
    }
}
