//! Iris Core facade: single application service entry point shared by the
//! desktop UI, Iris Bridge, and the MCP server.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, bail};
use iris_common::{
    Approval, BridgeEvent, ChatViewMode, Conversation, ConversationLink, EventStatus, IrisConfig,
    IrisPaths, MemoryItem, MemoryScope, Message, PermissionAction, ProviderDescriptor,
    ProviderUsageSummary, Role, ToolExecution, load_config, new_id, now_ms, paths, save_config,
};
use iris_database::Database;
use iris_memory::MemoryService;
use iris_orchestrator::{
    ContextBuilder, ConversationContext, ConversationService, NewMessage, ToolService,
    extractive_summary,
};
use iris_permissions::PermissionManager;
use iris_platform::{CredentialStore, WindowsCredentialStore, provider_api_key_entry};
use iris_providers::{ProviderRegistry, ProviderResponse};
use iris_tools::{ToolDescriptor, ToolRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use iris_orchestrator::SearchHit;
pub use iris_orchestrator::ToolRequestResult;

pub const DEFAULT_CONVERSATION_TITLE: &str = "New chat";
pub const AUTO_PROVIDER_ID: &str = "auto";
pub const MAX_DELEGATION_DEPTH: u8 = 2;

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

/// Provider status for Settings UI. Secrets are never included; only whether
/// an environment variable or Credential Manager entry is present.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderReport {
    pub descriptor: ProviderDescriptor,
    /// `none`, `cli`, `env`, `credential_manager`, or `missing`.
    pub auth_kind: String,
    pub env_var: Option<String>,
    pub env_configured: bool,
    pub credential_stored: bool,
    pub usage: ProviderUsageSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSelection {
    pub provider_id: String,
    pub provider_name: String,
    pub reason: String,
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffOutcome {
    pub conversation_id: String,
    pub from_provider: Option<String>,
    pub to_provider: String,
    pub event_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationOutcome {
    pub conversation: Conversation,
    pub parent_conversation_id: Option<String>,
    pub provider_id: String,
    pub provider_name: String,
    pub routing_reason: String,
    pub assistant_message_id: String,
    pub response_content: String,
    #[serde(default)]
    pub usage: Value,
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
    credentials: Arc<dyn CredentialStore>,
}

impl IrisCore {
    /// Open Iris using the standard data directory or `IRIS_DATA_DIR`.
    /// API keys fall back to Windows Credential Manager.
    pub fn init() -> Result<Self> {
        Self::open_at(paths())
    }

    /// Open Iris at explicit paths, creating default config on first run.
    pub fn open_at(paths: IrisPaths) -> Result<Self> {
        Self::open_at_with_credentials(paths, Arc::new(WindowsCredentialStore::default()))
    }

    /// Open Iris with an explicit credential store (used by tests/headless).
    pub fn open_at_with_credentials(
        paths: IrisPaths,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<Self> {
        let config = load_config(&paths)?;
        Self::build(paths, config, credentials)
    }

    /// Open Iris with an explicit in-memory config (does not read config file).
    pub fn open_with_config(paths: IrisPaths, config: IrisConfig) -> Result<Self> {
        Self::build(paths, config, Arc::new(WindowsCredentialStore::default()))
    }

    /// Open Iris with explicit config and credential store (tests/headless).
    pub fn open_with_config_and_credentials(
        paths: IrisPaths,
        config: IrisConfig,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<Self> {
        Self::build(paths, config, credentials)
    }

    fn build(
        paths: IrisPaths,
        config: IrisConfig,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<Self> {
        iris_common::ensure_workspace_roots(&config)?;
        let db = Database::open(&paths.db_path)?;
        let memory = MemoryService::new(db.clone());
        let conversations = ConversationService::new(db.clone(), memory.clone());
        let context_builder =
            ContextBuilder::new(db.clone(), memory.clone()).with_context_config(&config.context);
        let permissions = PermissionManager::from_config(&config)
            .map_err(|e| anyhow::anyhow!("permission/workspace setup failed: {e}"))?;
        let tools = ToolService::new(
            db.clone(),
            ToolRegistry::builtin(),
            permissions,
            config.browser.clone(),
            config.desktop.clone(),
            paths.data_dir.clone(),
        );
        let providers = ProviderRegistry::from_config_with_credentials(
            &config.providers,
            Some(credentials.clone()),
        );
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
            credentials,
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
        self.tools = ToolService::new(
            self.db.clone(),
            ToolRegistry::builtin(),
            permissions,
            config.browser.clone(),
            config.desktop.clone(),
            self.paths.data_dir.clone(),
        );
        self.context_builder = ContextBuilder::new(self.db.clone(), self.memory.clone())
            .with_context_config(&config.context);
        self.providers = ProviderRegistry::from_config_with_credentials(
            &config.providers,
            Some(self.credentials.clone()),
        );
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

    /// Persist the chat display mode (combined / per-provider) for one
    /// conversation. Presentation-only; provider context is never filtered.
    pub fn set_chat_view_mode(&self, id: &str, mode: ChatViewMode) -> Result<Conversation> {
        self.conversations.set_view_mode(id, mode)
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

    pub fn messages_window(
        &self,
        conversation_id: &str,
        limit: usize,
        offset: usize,
        from_start: bool,
    ) -> Result<(Vec<Message>, usize)> {
        self.conversations
            .messages_window(conversation_id, limit, offset, from_start)
    }

    pub fn append_message(&self, new: NewMessage<'_>) -> Result<(Message, bool)> {
        self.conversations.append_message(new)
    }

    /// Append a message synced from a verified Claude-in-Chrome account. The
    /// server assigns provider/account ids and rejects writes unless the chat is
    /// currently shared to MCP.
    pub fn append_claude_message(
        &self,
        account_id: &str,
        conversation_id: &str,
        role: Role,
        content: &str,
        idempotency_key: Option<&str>,
    ) -> Result<(Message, bool)> {
        self.conversations.append_claude_message(
            account_id,
            conversation_id,
            role,
            content,
            idempotency_key,
        )
    }

    /// Manually selected Chrome profile -> Claude 1-4 bindings.
    pub fn claude_chrome_profiles(&self) -> Result<Vec<iris_common::ClaudeChromeProfileBinding>> {
        Ok(self.db.list_claude_profile_bindings()?)
    }

    /// Confirm a manually selected Chrome profile for a Claude slot. Existing
    /// slots and profiles cannot be rebound until the slot is removed.
    pub fn confirm_claude_chrome_profile(
        &self,
        slot: u8,
        profile_key: &str,
        profile_name: &str,
    ) -> Result<iris_common::ClaudeChromeProfileBinding> {
        Ok(self
            .db
            .confirm_claude_profile_binding(slot, profile_key, profile_name)?)
    }

    /// Remove a Chrome profile binding from a Claude slot. Other slots keep
    /// their numbers; the removed slot can be assigned a different profile.
    pub fn remove_claude_chrome_profile(
        &self,
        slot: u8,
    ) -> Result<Option<iris_common::ClaudeChromeProfileBinding>> {
        Ok(self.db.remove_claude_profile_binding(slot)?)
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

    pub fn search_conversations(&self, query: &str, limit: usize) -> Result<Vec<Conversation>> {
        if query.trim().is_empty() {
            bail!("query must not be empty");
        }
        Ok(self.db.search_conversations(query.trim(), limit)?)
    }

    pub fn search_memory(&self, query: &str, limit: usize) -> Result<Vec<MemoryItem>> {
        if query.trim().is_empty() {
            bail!("query must not be empty");
        }
        Ok(self.db.search_all_memory(query.trim(), limit)?)
    }

    pub fn conversation_links(&self, conversation_id: &str) -> Result<Vec<ConversationLink>> {
        self.db.require_conversation(conversation_id)?;
        Ok(self.db.list_conversation_links(conversation_id)?)
    }

    pub fn unlink_conversation(
        &self,
        conversation_id: &str,
        external_client: &str,
        external_reference: &str,
    ) -> Result<bool> {
        self.db.require_conversation(conversation_id)?;
        Ok(self.db.remove_conversation_link(
            conversation_id,
            external_client.trim(),
            external_reference.trim(),
        )?)
    }

    /// Deterministically summarize a conversation and persist it (emits
    /// `conversation.summary_updated`). Uses no external provider or quota.
    pub fn summarize_conversation(&self, conversation_id: &str) -> Result<Conversation> {
        let messages = self.db.list_messages(conversation_id, None)?;
        if messages.is_empty() {
            bail!("conversation has no messages to summarize yet");
        }
        let summary = extractive_summary(&messages, 2_000);
        self.conversations.update_summary(conversation_id, &summary)
    }

    // -----------------------------------------------------------------------
    // Chat / provider orchestration
    // -----------------------------------------------------------------------

    pub fn provider_descriptors(&self) -> Vec<ProviderDescriptor> {
        self.providers.descriptors()
    }

    /// Provider capability/status matrix for Settings UI: descriptor, auth
    /// source (never the secret), and aggregated API usage.
    pub fn provider_reports(&self) -> Result<Vec<ProviderReport>> {
        let cfg = &self.config.providers;
        let mut reports = Vec::new();
        for descriptor in self.providers.descriptors() {
            let (env_var, credential_stored) = match descriptor.id.as_str() {
                "openai-compatible" => (
                    Some(cfg.openai_api_key_env.clone()),
                    self.credential_stored_quiet("openai-compatible"),
                ),
                "google-gemini" => (
                    Some(cfg.gemini_api_key_env.clone()),
                    self.credential_stored_quiet("google-gemini"),
                ),
                _ => (None, false),
            };
            let env_configured = env_var
                .as_deref()
                .map(|name| {
                    std::env::var(name)
                        .map(|v| !v.trim().is_empty())
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            let auth_kind = match descriptor.id.as_str() {
                "iris-echo" => "none",
                "opencode" | "codex" => "cli",
                _ if env_configured => "env",
                _ if credential_stored => "credential_manager",
                _ => "missing",
            }
            .to_string();
            let usage = self.db.provider_usage_summary(&descriptor.id)?;
            reports.push(ProviderReport {
                descriptor,
                auth_kind,
                env_var,
                env_configured,
                credential_stored,
                usage,
            });
        }
        Ok(reports)
    }

    fn credential_stored_quiet(&self, provider_id: &str) -> bool {
        self.credentials
            .get(&provider_api_key_entry(provider_id))
            .ok()
            .flatten()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    }

    /// Save a provider API key to Windows Credential Manager. The secret is
    /// never written to SQLite or `config.toml`.
    pub fn store_provider_credential(&self, provider_id: &str, api_key: &str) -> Result<()> {
        let provider_id = provider_id.trim();
        if provider_id.is_empty() {
            bail!("provider id must not be empty");
        }
        if self.providers.get(provider_id).is_none() {
            bail!("unknown provider: {provider_id}");
        }
        let api_key = api_key.trim();
        if api_key.is_empty() {
            bail!("API key must not be empty");
        }
        self.credentials
            .set(&provider_api_key_entry(provider_id), api_key)?;
        self.db.upsert_credential_account(provider_id, true)?;
        Ok(())
    }

    /// Delete a provider API key from the credential store and mark its
    /// metadata account as disconnected.
    pub fn remove_provider_credential(&self, provider_id: &str) -> Result<()> {
        let provider_id = provider_id.trim();
        if provider_id.is_empty() {
            bail!("provider id must not be empty");
        }
        self.credentials
            .delete(&provider_api_key_entry(provider_id))?;
        self.db.upsert_credential_account(provider_id, false)?;
        Ok(())
    }

    pub fn provider_credential_stored(&self, provider_id: &str) -> Result<bool> {
        Ok(self
            .credentials
            .get(&provider_api_key_entry(provider_id.trim()))?
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false))
    }

    pub fn provider_usage_summary(&self, provider_id: &str) -> Result<ProviderUsageSummary> {
        Ok(self.db.provider_usage_summary(provider_id)?)
    }

    pub fn default_provider(&self) -> String {
        if self.config.active_provider.trim().is_empty() {
            "iris-echo".to_string()
        } else {
            self.config.active_provider.clone()
        }
    }

    /// Preferred provider recorded for a conversation via an explicit handoff.
    pub fn preferred_provider(&self, conversation_id: &str) -> Result<Option<String>> {
        self.db.require_conversation(conversation_id)?;
        let key = format!("preferred_provider:{conversation_id}");
        Ok(self
            .db
            .get_setting(&key)?
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()))
    }

    /// Explicit context handoff: record the target provider for this
    /// conversation and enqueue a `conversation.handoff` event. Auto routing
    /// and UI/MCP callers can then continue the same conversation on it.
    pub fn handoff_conversation(
        &self,
        conversation_id: &str,
        target_provider_id: &str,
        note: Option<&str>,
    ) -> Result<HandoffOutcome> {
        let target = target_provider_id.trim();
        if target.is_empty() || target == AUTO_PROVIDER_ID {
            bail!("target provider must be a concrete provider, not '{target}'");
        }
        let descriptor = self
            .providers
            .descriptors()
            .into_iter()
            .find(|d| d.id == target)
            .ok_or_else(|| anyhow::anyhow!("unknown provider: {target}"))?;
        if descriptor.status != "ready" {
            bail!(
                "target provider is not ready yet: {} ({})",
                descriptor.name,
                descriptor.status
            );
        }
        self.db.require_conversation(conversation_id)?;
        let from_provider = match self.preferred_provider(conversation_id)? {
            Some(existing) => Some(existing),
            None => self
                .db
                .list_messages(conversation_id, Some(100))?
                .into_iter()
                .rev()
                .find_map(|m| m.provider.filter(|p| !p.trim().is_empty())),
        };
        self.db
            .set_setting(&format!("preferred_provider:{conversation_id}"), target)?;
        let at = now_ms();
        let payload = json!({
            "conversation_id": conversation_id,
            "from_provider": from_provider,
            "to_provider": target,
            "note": note,
            "at": at,
        });
        let (event, _) = self.db.enqueue_event(
            "conversation.handoff",
            conversation_id,
            &payload,
            &format!("conversation.handoff:{}", new_id("evt")),
        )?;
        let _ = self.db.touch_conversation(conversation_id, at);
        Ok(HandoffOutcome {
            conversation_id: conversation_id.to_string(),
            from_provider,
            to_provider: target.to_string(),
            event_id: event.id,
        })
    }

    /// Automatic provider selection based on readiness, task hints, and the
    /// configured default provider. Deterministic and free of network calls.
    pub fn select_provider(
        &self,
        task_hint: Option<&str>,
        preferred: Option<&str>,
    ) -> Result<ProviderSelection> {
        self.route_provider(task_hint, preferred)
    }

    fn route_provider(
        &self,
        task_hint: Option<&str>,
        preferred: Option<&str>,
    ) -> Result<ProviderSelection> {
        let descriptors = self.providers.descriptors();
        let ready: Vec<&ProviderDescriptor> =
            descriptors.iter().filter(|d| d.status == "ready").collect();
        let candidates: Vec<String> = ready.iter().map(|d| d.id.clone()).collect();
        if let Some(pref) = preferred
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != AUTO_PROVIDER_ID)
        {
            let descriptor = descriptors
                .iter()
                .find(|d| d.id == pref)
                .ok_or_else(|| anyhow::anyhow!("unknown provider: {pref}"))?;
            if descriptor.status != "ready" {
                bail!(
                    "preferred provider is not ready yet: {} ({})",
                    descriptor.name,
                    descriptor.status
                );
            }
            return Ok(ProviderSelection {
                provider_id: descriptor.id.clone(),
                provider_name: descriptor.name.clone(),
                reason: "preferred/handoff provider".to_string(),
                candidates,
            });
        }
        if ready.is_empty() {
            bail!("no provider ready; configure an API key/CLI first");
        }
        let hint = task_hint.unwrap_or_default().to_lowercase();
        let coding = [
            "code",
            "kode",
            "coding",
            "rust",
            "python",
            "javascript",
            "typescript",
            "bug",
            "error",
            "refactor",
            "implement",
            "git",
            "repo",
            "build",
            "compile",
            "test",
            "debug",
            "script",
        ]
        .iter()
        .any(|kw| hint.contains(kw));
        let writing = [
            "ringkas",
            "summary",
            "summarize",
            "analisis",
            "analyze",
            "research",
            "riset",
            "docs",
            "dokumen",
            "tulis",
            "translate",
            "terjemah",
        ]
        .iter()
        .any(|kw| hint.contains(kw));
        let default_id = self.default_provider();
        let mut scored: Vec<(i32, &ProviderDescriptor)> = ready
            .iter()
            .map(|descriptor| {
                let has_agent = descriptor.capabilities.iter().any(|c| c == "agent-runtime");
                let has_usage = descriptor.capabilities.iter().any(|c| c == "usage");
                let mut score = 0;
                if coding && has_agent {
                    score += 5;
                }
                if coding && has_usage {
                    score += 1;
                }
                if writing && has_usage {
                    score += 4;
                }
                if descriptor.id == default_id {
                    score += 2;
                }
                if descriptor.id == "iris-echo" {
                    score += 1;
                }
                (score, *descriptor)
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        let (_, chosen) = scored
            .first()
            .ok_or_else(|| anyhow::anyhow!("no provider ready"))?;
        let reason = if coding && chosen.capabilities.iter().any(|c| c == "agent-runtime") {
            "coding task prioritized to a ready agent-runtime"
        } else if writing && chosen.capabilities.iter().any(|c| c == "usage") {
            "summary/analysis task prioritized to a provider with usage"
        } else if chosen.id == default_id {
            "default provider ready"
        } else {
            "ready provider with the highest routing score"
        };
        Ok(ProviderSelection {
            provider_id: chosen.id.clone(),
            provider_name: chosen.name.clone(),
            reason: reason.to_string(),
            candidates: scored.iter().map(|(_, d)| d.id.clone()).collect(),
        })
    }

    /// Create a child conversation and run a delegated task on a selected
    /// provider. The parent-child relationship is stored as a conversation
    /// link (`external_client = "parent"`).
    #[allow(clippy::too_many_arguments)]
    pub async fn delegate_task(
        &self,
        parent_conversation_id: Option<&str>,
        title: &str,
        task: &str,
        provider_id: Option<&str>,
        model: Option<&str>,
        depth: u8,
    ) -> Result<DelegationOutcome> {
        if depth > MAX_DELEGATION_DEPTH {
            bail!("delegation depth exceeds limit {MAX_DELEGATION_DEPTH}");
        }
        let task = task.trim();
        if task.is_empty() {
            bail!("task must not be empty");
        }
        let parent = parent_conversation_id
            .map(str::trim)
            .filter(|p| !p.is_empty());
        if let Some(parent_id) = parent {
            self.db.require_conversation(parent_id)?;
        }
        let title = title.trim();
        let title = if title.is_empty() {
            task.lines()
                .next()
                .unwrap_or("Delegated task")
                .chars()
                .take(48)
                .collect::<String>()
        } else {
            title.chars().take(96).collect()
        };
        let preferred = provider_id
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != AUTO_PROVIDER_ID);
        let selection = self.route_provider(Some(task), preferred)?;

        let conversation = self.create_conversation(&title, "agent-delegation")?;
        if let Some(parent_id) = parent {
            let _ = self.link_conversation(&conversation.id, "parent", parent_id)?;
        }
        let outcome = self
            .send_message(
                &conversation.id,
                &selection.provider_id,
                task,
                model.map(str::to_string),
            )
            .await?;
        let conversation = self.get_conversation(&conversation.id)?;
        Ok(DelegationOutcome {
            conversation,
            parent_conversation_id: parent.map(str::to_string),
            provider_id: selection.provider_id,
            provider_name: selection.provider_name,
            routing_reason: selection.reason,
            assistant_message_id: outcome.assistant_message.id,
            response_content: outcome.response.content,
            usage: outcome.response.usage.clone().unwrap_or_else(|| json!({})),
        })
    }

    /// Send a user message and get a normalized assistant response. Context is
    /// assembled explicitly from history, summary, and relevant memory. Pass
    /// provider id `"auto"` to use readiness + task-aware routing.
    pub async fn send_message(
        &self,
        conversation_id: &str,
        provider_id: &str,
        content: &str,
        model: Option<String>,
    ) -> Result<SendMessageOutcome> {
        let resolved_provider_id =
            if provider_id.trim().is_empty() || provider_id.trim() == AUTO_PROVIDER_ID {
                let preferred = self.preferred_provider(conversation_id)?;
                self.route_provider(Some(content), preferred.as_deref())?
                    .provider_id
            } else {
                provider_id.trim().to_string()
            };
        if self.providers.get(&resolved_provider_id).is_none() {
            bail!("unknown provider: {resolved_provider_id}");
        }
        let conversation = self.conversations.get_conversation(conversation_id)?;

        let (user_message, _) = self.conversations.append_message(NewMessage {
            conversation_id,
            role: Role::User,
            content,
            provider: Some(&resolved_provider_id),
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

        self.generate_reply(conversation_id, &resolved_provider_id, user_message, model)
            .await
    }

    /// Retry the provider reply for the last user message without appending a
    /// duplicate user message. Used by the inline "Try again" action after a
    /// provider failure (the failed question is already stored).
    pub async fn retry_reply(
        &self,
        conversation_id: &str,
        model: Option<String>,
    ) -> Result<SendMessageOutcome> {
        let messages = self.messages(conversation_id, None)?;
        let Some(last) = messages.last() else {
            bail!("no user message to retry");
        };
        if last.role != Role::User {
            bail!("the last message is not an unanswered user message");
        }
        let provider_id = last
            .provider
            .clone()
            .ok_or_else(|| anyhow::anyhow!("last user message has no provider"))?;
        self.generate_reply(conversation_id, &provider_id, last.clone(), model)
            .await
    }

    async fn generate_reply(
        &self,
        conversation_id: &str,
        resolved_provider_id: &str,
        user_message: Message,
        model: Option<String>,
    ) -> Result<SendMessageOutcome> {
        let provider = self
            .providers
            .get(resolved_provider_id)
            .ok_or_else(|| anyhow::anyhow!("unknown provider: {resolved_provider_id}"))?;
        let workspace_roots = self.tools.permissions().workspace_roots().to_vec();
        let mut request = self
            .context_builder
            .build_request(conversation_id, &workspace_roots)?;
        request.model = model;

        let response = provider.send(request).await?;

        let (assistant_message, _) = self.conversations.append_message(NewMessage {
            conversation_id,
            role: Role::Assistant,
            content: &response.content,
            provider: Some(resolved_provider_id),
            account_id: None,
            source: "provider",
            idempotency_key: None,
        })?;

        if let Some(usage) = &response.usage {
            let prompt_tokens = usage.get("prompt_tokens").and_then(Value::as_i64);
            let completion_tokens = usage.get("completion_tokens").and_then(Value::as_i64);
            let total_tokens = usage.get("total_tokens").and_then(Value::as_i64);
            let _ = self.db.insert_provider_usage(
                resolved_provider_id,
                Some(conversation_id),
                Some(&assistant_message.id),
                response.model.as_deref(),
                prompt_tokens,
                completion_tokens,
                total_tokens,
                Some(usage),
            );
        }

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

    pub fn delete_memory_item(&self, id: &str) -> Result<bool> {
        let deleted = self.db.delete_memory(id)?;
        if deleted {
            let payload = json!({ "id": id });
            let _ = self.db.enqueue_event(
                "memory.deleted",
                "",
                &payload,
                &format!("memory.deleted:{}", new_id("evt")),
            )?;
        }
        Ok(deleted)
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
    use iris_platform::InMemoryCredentialStore;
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

    fn open_core_with_store(store: Arc<InMemoryCredentialStore>) -> IrisCore {
        let paths = temp_paths();
        let mut config = iris_common::default_config(&paths);
        config.providers.openai_api_key_env =
            format!("IRIS_TEST_UNSET_OPENAI_{}", iris_common::new_id("e"));
        config.providers.gemini_api_key_env =
            format!("IRIS_TEST_UNSET_GEMINI_{}", iris_common::new_id("e"));
        IrisCore::open_with_config_and_credentials(paths, config, store).unwrap()
    }

    fn open_core() -> IrisCore {
        open_core_with_store(Arc::new(InMemoryCredentialStore::default()))
    }

    #[test]
    fn claude_sync_requires_shared_chat_verified_identity_and_idempotency() {
        let core = open_core();
        let conv = core.create_conversation("Shared target", "harness").unwrap();
        let other = core.create_conversation("Other", "harness").unwrap();

        let no_share = core.append_claude_message(
            "claude-1",
            &conv.id,
            Role::User,
            "hello",
            Some("u-1"),
        );
        assert!(no_share.is_err());

        core.set_active_conversation(&conv.id).unwrap();
        let (user_message, created) = core
            .append_claude_message("claude-1", &conv.id, Role::User, "hello", Some("u-1"))
            .unwrap();
        assert!(created);
        assert_eq!(user_message.role, Role::User);
        assert_eq!(user_message.provider.as_deref(), Some("claude-1"));
        assert_eq!(user_message.account_id.as_deref(), Some("claude-1"));
        assert_eq!(user_message.source, "claude_chrome");
        assert_eq!(
            user_message.idempotency_key.as_deref(),
            Some("claude:claude-1:u-1")
        );

        // Retry with the same key returns the same message and does not enqueue another.
        let before_events = core.event_counts().unwrap();
        let (retry, created_again) = core
            .append_claude_message("claude-1", &conv.id, Role::User, "hello", Some("u-1"))
            .unwrap();
        assert!(!created_again);
        assert_eq!(retry.id, user_message.id);
        assert_eq!(core.event_counts().unwrap(), before_events);
        assert_eq!(core.messages(&conv.id, None).unwrap().len(), 1);

        // Another account must not collide with the first account's idempotency namespace.
        let (other_account, created_other) = core
            .append_claude_message("claude-2", &conv.id, Role::Assistant, "hi", Some("u-1"))
            .unwrap();
        assert!(created_other);
        assert_ne!(other_account.id, user_message.id);
        assert_eq!(other_account.provider.as_deref(), Some("claude-2"));

        let (answer, created_answer) = core
            .append_claude_message(
                "claude-1",
                &conv.id,
                Role::Assistant,
                "final answer",
                Some("a-1"),
            )
            .unwrap();
        assert!(created_answer);
        assert_eq!(answer.role, Role::Assistant);

        // Invalid identity/role/content/key are rejected.
        assert!(
            core.append_claude_message("claude-9", &conv.id, Role::User, "x", Some("k"))
                .is_err()
        );
        assert!(
            core.append_claude_message("claude-1", &conv.id, Role::System, "x", Some("k"))
                .is_err()
        );
        assert!(
            core.append_claude_message("claude-1", &conv.id, Role::User, "   ", Some("k"))
                .is_err()
        );
        assert!(
            core.append_claude_message("claude-1", &conv.id, Role::User, "x", None)
                .is_err()
        );

        // A different shared chat is the only accepted target while it is active.
        core.set_active_conversation(&other.id).unwrap();
        assert!(
            core.append_claude_message("claude-1", &conv.id, Role::User, "x", Some("u-2"))
                .is_err()
        );
        core.append_claude_message("claude-1", &other.id, Role::User, "there", Some("u-3"))
            .unwrap();

        // Once sharing is turned off, even a retry of an old key is rejected.
        core.clear_active_conversation().unwrap();
        let after_unshare = core.append_claude_message(
            "claude-1",
            &other.id,
            Role::User,
            "after unshare",
            Some("u-4"),
        );
        assert!(after_unshare.is_err());
        assert!(
            core.append_claude_message("claude-1", &conv.id, Role::User, "hello", Some("u-1"))
                .is_err()
        );
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[test]
    fn claude_chrome_profile_bindings_survive_restarts() {
        let paths = temp_paths();
        let make_core = || {
            let mut config = iris_common::default_config(&paths);
            config.providers.openai_api_key_env =
                format!("IRIS_TEST_UNSET_OPENAI_{}", iris_common::new_id("e"));
            config.providers.gemini_api_key_env =
                format!("IRIS_TEST_UNSET_GEMINI_{}", iris_common::new_id("e"));
            IrisCore::open_with_config_and_credentials(
                paths.clone(),
                config,
                Arc::new(InMemoryCredentialStore::default()),
            )
            .unwrap()
        };
        let core = make_core();
        let first = core
            .confirm_claude_chrome_profile(1, "Default", "Main Profile")
            .unwrap();
        assert_eq!(first.slot, 1);
        core.confirm_claude_chrome_profile(2, "Profile 7", "Work Profile")
            .unwrap();
        assert!(
            core.confirm_claude_chrome_profile(1, "Profile 9", "Other")
                .is_err()
        );
        let duplicate = core
            .confirm_claude_chrome_profile(3, "Default", "Reuse")
            .unwrap_err()
            .to_string();
        assert!(
            duplicate.contains("already used by Claude 1"),
            "unexpected error: {duplicate}"
        );
        assert!(
            core.confirm_claude_chrome_profile(5, "Profile 5", "Bad slot")
                .is_err()
        );
        drop(core);

        let reopened = make_core();
        let bindings = reopened.claude_chrome_profiles().unwrap();
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0].slot, 1);
        assert_eq!(bindings[0].profile_key, "Default");
        assert_eq!(bindings[0].profile_name, "Main Profile");
        assert_eq!(bindings[1].slot, 2);
        assert_eq!(bindings[1].profile_key, "Profile 7");
        let _ = std::fs::remove_dir_all(reopened.data_dir());
    }

    #[test]
    fn removing_claude_chrome_profile_frees_slot_without_shifting_other_numbers() {
        let paths = temp_paths();
        let make_core = || {
            let mut config = iris_common::default_config(&paths);
            config.providers.openai_api_key_env =
                format!("IRIS_TEST_UNSET_OPENAI_{}", iris_common::new_id("e"));
            config.providers.gemini_api_key_env =
                format!("IRIS_TEST_UNSET_GEMINI_{}", iris_common::new_id("e"));
            IrisCore::open_with_config_and_credentials(
                paths.clone(),
                config,
                Arc::new(InMemoryCredentialStore::default()),
            )
            .unwrap()
        };
        let core = make_core();
        core.confirm_claude_chrome_profile(1, "Default", "Main")
            .unwrap();
        core.confirm_claude_chrome_profile(2, "Profile 7", "Work")
            .unwrap();
        core.confirm_claude_chrome_profile(3, "Profile 8", "Three")
            .unwrap();
        let removed = core.remove_claude_chrome_profile(2).unwrap().unwrap();
        assert_eq!(removed.profile_key, "Profile 7");
        assert!(core.remove_claude_chrome_profile(2).unwrap().is_none());
        assert!(core.remove_claude_chrome_profile(5).is_err());
        let bindings = core.claude_chrome_profiles().unwrap();
        assert_eq!(
            bindings
                .iter()
                .map(|b| (b.slot, b.profile_key.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, "Default"), (3, "Profile 8")]
        );
        // The freed slot number is reused and the removed profile can be
        // assigned again without shifting Claude 1 or Claude 3.
        core.confirm_claude_chrome_profile(2, "Profile 7", "Work")
            .unwrap();
        drop(core);

        let reopened = make_core();
        reopened.remove_claude_chrome_profile(2).unwrap();
        reopened
            .confirm_claude_chrome_profile(2, "Profile 9", "Replacement")
            .unwrap();
        let bindings = reopened.claude_chrome_profiles().unwrap();
        assert_eq!(
            bindings
                .iter()
                .map(|b| (b.slot, b.profile_key.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (1, "Default"),
                (2, "Profile 9"),
                (3, "Profile 8"),
            ]
        );
        let _ = std::fs::remove_dir_all(reopened.data_dir());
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

    #[test]
    fn messages_window_pages_from_start_and_end_with_total() {
        let core = open_core();
        let conv = core.create_conversation("Window", "harness").unwrap();
        for i in 1..=7 {
            let content = format!("pesan-{i}");
            let key = format!("window-{i}");
            core.append_message(iris_orchestrator::NewMessage {
                conversation_id: &conv.id,
                role: Role::User,
                content: &content,
                provider: None,
                account_id: None,
                source: "test",
                idempotency_key: Some(&key),
            })
            .unwrap();
        }
        let contents = |messages: Vec<Message>| -> Vec<String> {
            messages.into_iter().map(|m| m.content).collect()
        };

        let (head, total) = core.messages_window(&conv.id, 3, 0, true).unwrap();
        assert_eq!(total, 7);
        assert_eq!(contents(head), ["pesan-1", "pesan-2", "pesan-3"]);

        let (tail, total) = core.messages_window(&conv.id, 2, 0, false).unwrap();
        assert_eq!(total, 7);
        assert_eq!(contents(tail), ["pesan-6", "pesan-7"]);

        let (middle, total) = core.messages_window(&conv.id, 2, 2, false).unwrap();
        assert_eq!(total, 7);
        assert_eq!(contents(middle), ["pesan-4", "pesan-5"]);

        let (end, total) = core.messages_window(&conv.id, 5, 5, true).unwrap();
        assert_eq!(total, 7);
        assert_eq!(contents(end), ["pesan-6", "pesan-7"]);

        let (beyond, total) = core.messages_window(&conv.id, 3, 99, true).unwrap();
        assert_eq!(total, 7);
        assert!(beyond.is_empty());
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn multi_root_workspace_is_prompted_and_executable() {
        let paths = temp_paths();
        let mut config = iris_common::default_config(&paths);
        let second = paths.data_dir.join("coding");
        config
            .workspace
            .roots
            .push(second.to_string_lossy().to_string());
        config.providers.openai_api_key_env =
            format!("IRIS_TEST_UNSET_OPENAI_{}", iris_common::new_id("e"));
        config.providers.gemini_api_key_env =
            format!("IRIS_TEST_UNSET_GEMINI_{}", iris_common::new_id("e"));
        let core = IrisCore::open_with_config_and_credentials(
            paths,
            config,
            Arc::new(InMemoryCredentialStore::default()),
        )
        .unwrap();
        let conv = core.create_conversation("Multi root", "harness").unwrap();
        let request = core
            .context_builder
            .build_request(&conv.id, &core.workspace_roots())
            .unwrap();
        let prompt = request.system_prompt.unwrap_or_default();
        assert!(prompt.contains("Allowed workspace roots"));
        assert!(prompt.contains(&second.to_string_lossy().to_string()));
        assert_eq!(request.workspace_roots.len(), 2);

        let file = second.join("hello.txt");
        std::fs::write(&file, "dari root kedua").unwrap();
        let read = core
            .request_tool_execution(
                None,
                None,
                "fs.read_file",
                &json!({ "path": file.to_string_lossy() }),
            )
            .await
            .unwrap();
        assert_eq!(read.status, "success");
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
    fn provider_credentials_use_store_and_usage_summary_is_tracked() {
        let store = Arc::new(InMemoryCredentialStore::default());
        let core = open_core_with_store(store.clone());
        assert!(
            !core
                .provider_credential_stored("openai-compatible")
                .unwrap()
        );
        let before = core
            .provider_reports()
            .unwrap()
            .into_iter()
            .find(|r| r.descriptor.id == "openai-compatible")
            .unwrap();
        assert_eq!(before.auth_kind, "missing");
        assert!(before.descriptor.status.starts_with("needs_api_key:"));

        core.store_provider_credential("openai-compatible", "sk-test-local")
            .unwrap();
        assert_eq!(
            store
                .get(&provider_api_key_entry("openai-compatible"))
                .unwrap()
                .as_deref(),
            Some("sk-test-local")
        );
        assert!(
            core.provider_credential_stored("openai-compatible")
                .unwrap()
        );
        let after = core
            .provider_reports()
            .unwrap()
            .into_iter()
            .find(|r| r.descriptor.id == "openai-compatible")
            .unwrap();
        assert_eq!(after.auth_kind, "credential_manager");
        assert_eq!(after.descriptor.status, "ready");
        let accounts = core.db().list_accounts(Some("openai-compatible")).unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].connection_status, "connected");
        // Secret must never be persisted in SQLite.
        let raw_db = std::fs::read(core.paths().db_path.clone()).unwrap_or_default();
        assert!(
            !raw_db
                .windows(b"sk-test-local".len())
                .any(|w| w == b"sk-test-local")
        );

        core.remove_provider_credential("openai-compatible")
            .unwrap();
        assert!(
            !core
                .provider_credential_stored("openai-compatible")
                .unwrap()
        );
        let accounts = core.db().list_accounts(Some("openai-compatible")).unwrap();
        assert_eq!(accounts[0].connection_status, "disconnected");

        core.db()
            .insert_provider_usage(
                "openai-compatible",
                None,
                None,
                Some("test-model"),
                Some(10),
                Some(5),
                Some(15),
                Some(&json!({"prompt_tokens": 10})),
            )
            .unwrap();
        let usage = core.provider_usage_summary("openai-compatible").unwrap();
        assert_eq!(usage.requests, 1);
        assert_eq!(usage.prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 5);
        assert_eq!(usage.total_tokens, 15);
        assert!(usage.last_used_at.is_some());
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

    #[tokio::test]
    async fn context_budget_auto_summarizes_and_registry_exposes_phase5_tools() {
        let paths = temp_paths();
        let mut config = iris_common::default_config(&paths);
        config.context.max_chars = 1_000;
        config.context.history_limit = 30;
        config.context.keep_recent_messages = 2;
        config.context.memory_limit = 0;
        let paths = paths.clone();
        config.providers.openai_api_key_env =
            format!("IRIS_TEST_UNSET_OPENAI_{}", iris_common::new_id("e"));
        config.providers.gemini_api_key_env =
            format!("IRIS_TEST_UNSET_GEMINI_{}", iris_common::new_id("e"));
        let core = IrisCore::open_with_config_and_credentials(
            paths,
            config,
            Arc::new(InMemoryCredentialStore::default()),
        )
        .unwrap();
        let conv = core.create_conversation("Budget", "harness").unwrap();
        for i in 0..6 {
            core.send_message(
                &conv.id,
                "iris-echo",
                &format!("pesan-{i} {}", "x".repeat(220)),
                None,
            )
            .await
            .unwrap();
        }
        let request = core.context_builder.build_request(&conv.id, &[]).unwrap();
        assert!(request.messages.len() < 12, "history was not trimmed");
        assert!(request.messages.len() >= 2);
        let prompt = request.system_prompt.clone().unwrap_or_default();
        assert!(prompt.contains("Earlier context auto-summary"));
        assert!(prompt.contains("pesan-0"));
        assert!(request.messages.iter().any(|m| m.role == "assistant"));

        let tools = core.list_tools();
        for name in [
            "browser.navigate",
            "browser.list_pages",
            "browser.read_text",
            "browser.screenshot",
            "desktop.list_windows",
            "desktop.focus_window",
            "desktop.list_controls",
            "desktop.invoke_control",
            "desktop.type_text",
            "desktop.screenshot",
        ] {
            let tool = tools
                .iter()
                .find(|t| t.descriptor.name == name)
                .unwrap_or_else(|| panic!("missing tool {name}"));
            assert_eq!(
                tool.decision, "needs_approval",
                "default decision for {name}"
            );
        }
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn summarize_memory_search_links_and_delegation() {
        let core = open_core();
        let conv = core.create_conversation("Topik Alpha", "harness").unwrap();
        core.send_message(&conv.id, "iris-echo", "pesan unik pertama", None)
            .await
            .unwrap();
        let summary = core.summarize_conversation(&conv.id).unwrap();
        let summary_text = summary.summary.unwrap_or_default();
        assert!(summary_text.contains("Summary"));
        assert!(summary_text.contains("pesan unik pertama"));
        assert!(
            core.search_conversations("Alpha", 10)
                .unwrap()
                .iter()
                .any(|c| c.id == conv.id)
        );
        assert!(!core.search_history("pesan unik", 10).unwrap().is_empty());

        let item = core
            .update_memory(
                MemoryScope::Global,
                None,
                "pref-kopi",
                "Randy suka kopi tubruk",
                &json!({}),
            )
            .unwrap();
        assert!(
            core.search_memory("tubruk", 10)
                .unwrap()
                .iter()
                .any(|m| m.id == item.id)
        );
        assert!(core.delete_memory_item(&item.id).unwrap());
        assert!(core.search_memory("tubruk", 10).unwrap().is_empty());

        let (_link, created) = core
            .link_conversation(&conv.id, "claude", "ref-123")
            .unwrap();
        assert!(created);
        assert!(
            core.conversation_links(&conv.id)
                .unwrap()
                .iter()
                .any(|l| l.external_reference == "ref-123")
        );
        assert!(
            core.unlink_conversation(&conv.id, "claude", "ref-123")
                .unwrap()
        );
        assert!(core.conversation_links(&conv.id).unwrap().is_empty());

        let delegated = core
            .delegate_task(Some(&conv.id), "", "halo delegasi", None, None, 0)
            .await
            .unwrap();
        assert_eq!(delegated.provider_id, "iris-echo");
        assert_eq!(delegated.conversation.source, "agent-delegation");
        assert!(delegated.response_content.contains("halo delegasi"));
        assert!(
            core.conversation_links(&delegated.conversation.id)
                .unwrap()
                .iter()
                .any(|l| l.external_client == "parent" && l.external_reference == conv.id)
        );
        assert!(
            core.delegate_task(None, "", "halo", None, None, 3)
                .await
                .is_err()
        );
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn handoff_and_deterministic_routing() {
        let store = Arc::new(InMemoryCredentialStore::default());
        let core = open_core_with_store(store);
        core.store_provider_credential("openai-compatible", "sk-local-test")
            .unwrap();
        let neutral = core.select_provider(Some("halo apa kabar"), None).unwrap();
        assert_eq!(neutral.provider_id, "iris-echo");
        let writing = core
            .select_provider(Some("tolong ringkas laporan ini"), None)
            .unwrap();
        assert_eq!(writing.provider_id, "openai-compatible");
        assert!(writing.reason.contains("summary"));

        let conv = core.create_conversation("Handoff", "harness").unwrap();
        core.send_message(&conv.id, "iris-echo", "awal", None)
            .await
            .unwrap();
        let outcome = core
            .handoff_conversation(&conv.id, "openai-compatible", Some("test handoff"))
            .unwrap();
        assert_eq!(outcome.from_provider.as_deref(), Some("iris-echo"));
        assert_eq!(outcome.to_provider, "openai-compatible");
        assert_eq!(
            core.preferred_provider(&conv.id).unwrap().as_deref(),
            Some("openai-compatible")
        );
        let events = core.claim_events(50).unwrap();
        assert!(
            events.iter().any(|e| {
                e.event_type == "conversation.handoff" && e.conversation_id == conv.id
            })
        );
        for event in events {
            let _ = core.complete_event(&event.id);
        }
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn chat_view_mode_persists_per_conversation() {
        let core = open_core();
        let first = core.create_conversation("First", "harness").unwrap();
        let second = core.create_conversation("Second", "harness").unwrap();
        assert_eq!(first.view_mode, ChatViewMode::Combined);
        let updated = core
            .set_chat_view_mode(&first.id, ChatViewMode::PerProvider)
            .unwrap();
        assert_eq!(updated.view_mode, ChatViewMode::PerProvider);
        assert_eq!(
            core.get_conversation(&first.id).unwrap().view_mode,
            ChatViewMode::PerProvider
        );
        assert_eq!(
            core.get_conversation(&second.id).unwrap().view_mode,
            ChatViewMode::Combined
        );
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn retry_reply_reuses_failed_user_message() {
        let core = open_core();
        let conv = core.create_conversation("Retry", "harness").unwrap();
        let (user, _) = core
            .append_message(iris_orchestrator::NewMessage {
                conversation_id: &conv.id,
                role: Role::User,
                content: "pertanyaan gagal",
                provider: Some("iris-echo"),
                account_id: None,
                source: "harness",
                idempotency_key: None,
            })
            .unwrap();
        let outcome = core.retry_reply(&conv.id, None).await.unwrap();
        assert_eq!(outcome.user_message.id, user.id);
        assert_eq!(
            outcome.assistant_message.provider.as_deref(),
            Some("iris-echo")
        );
        assert!(outcome.response.content.contains("pertanyaan gagal"));
        let messages = core.messages(&conv.id, None).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages.iter().filter(|m| m.role == Role::User).count(), 1);
        assert!(core.retry_reply(&conv.id, None).await.is_err());
        assert_eq!(core.messages(&conv.id, None).unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(core.data_dir());
    }

    #[tokio::test]
    async fn providers_read_history_from_other_providers() {
        let core = open_core();
        let conv = core
            .create_conversation("Shared context", "harness")
            .unwrap();
        core.append_message(iris_orchestrator::NewMessage {
            conversation_id: &conv.id,
            role: Role::User,
            content: "pertanyaan untuk opencode",
            provider: Some("opencode"),
            account_id: None,
            source: "harness",
            idempotency_key: None,
        })
        .unwrap();
        core.append_message(iris_orchestrator::NewMessage {
            conversation_id: &conv.id,
            role: Role::Assistant,
            content: "jawaban dari opencode",
            provider: Some("opencode"),
            account_id: None,
            source: "provider",
            idempotency_key: None,
        })
        .unwrap();
        let outcome = core
            .send_message(&conv.id, "iris-echo", "apa kata provider lain?", None)
            .await
            .unwrap();
        assert!(
            outcome.response.content.contains("received 3 messages"),
            "echo should see messages from other providers: {}",
            outcome.response.content
        );
        assert_eq!(outcome.user_message.provider.as_deref(), Some("iris-echo"));
        let _ = std::fs::remove_dir_all(core.data_dir());
    }
}
