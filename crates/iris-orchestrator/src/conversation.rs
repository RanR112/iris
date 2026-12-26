use anyhow::{Result, bail};
use iris_common::{
    BridgeEvent, ChatViewMode, Conversation, ConversationLink, MemoryItem, MemoryScope, Message,
    Role, now_ms,
};
use iris_database::NewInitialMessage;
use iris_memory::MemoryService;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct NewMessage<'a> {
    pub conversation_id: &'a str,
    pub role: Role,
    pub content: &'a str,
    pub provider: Option<&'a str>,
    pub account_id: Option<&'a str>,
    pub source: &'a str,
    pub idempotency_key: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub message: Message,
    pub conversation_title: String,
}

#[derive(Clone)]
pub struct ConversationService {
    db: iris_database::Database,
    memory: MemoryService,
}

impl ConversationService {
    pub fn new(db: iris_database::Database, memory: MemoryService) -> Self {
        Self { db, memory }
    }

    pub fn db(&self) -> &iris_database::Database {
        &self.db
    }

    pub fn memory(&self) -> &MemoryService {
        &self.memory
    }

    /// Create a harness-originated conversation and enqueue `conversation.created`.
    pub fn create_conversation(&self, title: &str, source: &str) -> Result<Conversation> {
        let key = format!("conversation.created:{}", iris_common::new_id("k"));
        let (conv, _) = self
            .db
            .create_conversation_with_initial(title, source, None, &key)?;
        Ok(conv)
    }

    /// Create a shared conversation with an optional explicit initial message.
    /// Retrying with the same `idempotency_key` returns the existing conversation.
    pub fn create_shared_conversation(
        &self,
        title: &str,
        source: &str,
        initial_content: Option<&str>,
        initial_provider: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<(Conversation, bool)> {
        let key = match idempotency_key {
            Some(k) if !k.trim().is_empty() => format!("mcp.create_conversation:{}", k.trim()),
            _ => format!("conversation.created:{}", iris_common::new_id("k")),
        };
        let initial = initial_content.map(|content| NewInitialMessage {
            role: Role::Assistant.as_str(),
            content,
            source,
            provider: initial_provider,
        });
        let (conv, created) = self
            .db
            .create_conversation_with_initial(title, source, initial, &key)?;
        Ok((conv, created))
    }

    pub fn get_conversation(&self, id: &str) -> Result<Conversation> {
        Ok(self.db.require_conversation(id)?)
    }

    pub fn list_conversations(&self, limit: usize) -> Result<Vec<Conversation>> {
        Ok(self.db.list_conversations(limit)?)
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> Result<Conversation> {
        Ok(self.db.rename_conversation(id, title)?)
    }

    pub fn set_view_mode(&self, id: &str, mode: ChatViewMode) -> Result<Conversation> {
        Ok(self.db.set_conversation_view_mode(id, mode)?)
    }

    pub fn set_active_conversation(&self, id: &str) -> Result<()> {
        Ok(self.db.set_active_conversation(id)?)
    }

    pub fn active_conversation(&self) -> Result<Option<Conversation>> {
        Ok(self.db.get_active_conversation()?)
    }

    /// Append a message atomically with its `message.appended` event.
    pub fn append_message(&self, new: NewMessage<'_>) -> Result<(Message, bool)> {
        if new.content.trim().is_empty() {
            bail!("message content must not be empty");
        }
        self.db.require_conversation(new.conversation_id)?;
        if let Some(key) = new.idempotency_key
            && let Some(existing) = self.db.find_message_by_idempotency_key(key)?
        {
            if existing.conversation_id != new.conversation_id {
                bail!("idempotency key already belongs to another conversation");
            }
            return Ok((existing, false));
        }
        let message = Message {
            id: iris_common::new_id("msg"),
            conversation_id: new.conversation_id.to_string(),
            role: new.role,
            provider: new.provider.map(str::to_string),
            account_id: new.account_id.map(str::to_string),
            source: new.source.to_string(),
            content: new.content.to_string(),
            idempotency_key: new.idempotency_key.map(str::to_string),
            created_at: now_ms(),
        };
        Ok(self.db.append_message_with_event(&message)?)
    }

    /// Append one Claude-in-Chrome message. These messages are only accepted
    /// while `conversation_id` is the currently shared conversation, and their
    /// provider/account are assigned by the server from the verified account
    /// identity rather than from client-supplied tool arguments.
    pub fn append_claude_message(
        &self,
        account_id: &str,
        conversation_id: &str,
        role: Role,
        content: &str,
        client_idempotency_key: Option<&str>,
    ) -> Result<(Message, bool)> {
        if !iris_common::is_claude_account_id(account_id) {
            bail!("unknown Claude account identity: {account_id}");
        }
        if !matches!(role, Role::User | Role::Assistant) {
            bail!("Claude-in-Chrome may only save user and assistant messages");
        }
        if content.trim().is_empty() {
            bail!("message content must not be empty");
        }
        let key = client_idempotency_key
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Claude-in-Chrome messages require an idempotency_key"))?;
        let scoped_key = format!("claude:{account_id}:{key}");
        let message = Message {
            id: iris_common::new_id("msg"),
            conversation_id: conversation_id.to_string(),
            role,
            provider: Some(account_id.to_string()),
            account_id: Some(account_id.to_string()),
            source: "claude_chrome".to_string(),
            content: content.to_string(),
            idempotency_key: Some(scoped_key),
            created_at: now_ms(),
        };
        Ok(self.db.append_message_if_shared_with_event(&message)?)
    }

    pub fn messages(&self, conversation_id: &str, limit: Option<usize>) -> Result<Vec<Message>> {
        self.db.require_conversation(conversation_id)?;
        Ok(self.db.list_messages(conversation_id, limit)?)
    }

    /// Return a chronological page of messages and the total count.
    pub fn messages_window(
        &self,
        conversation_id: &str,
        limit: usize,
        offset: usize,
        from_start: bool,
    ) -> Result<(Vec<Message>, usize)> {
        self.db.require_conversation(conversation_id)?;
        Ok(self
            .db
            .list_messages_window(conversation_id, limit, offset, from_start)?)
    }

    pub fn link_conversation(
        &self,
        conversation_id: &str,
        external_client: &str,
        external_reference: &str,
    ) -> Result<(ConversationLink, bool)> {
        if external_client.trim().is_empty() || external_reference.trim().is_empty() {
            bail!("external_client and external_reference must not be empty");
        }
        self.db.require_conversation(conversation_id)?;
        Ok(self.db.add_conversation_link(
            conversation_id,
            external_client.trim(),
            external_reference.trim(),
        )?)
    }

    pub fn update_summary(&self, conversation_id: &str, summary: &str) -> Result<Conversation> {
        Ok(self
            .db
            .update_conversation_summary(conversation_id, summary)?)
    }

    /// Full explicit context for MCP/clients: conversation, links, summary,
    /// recent messages, and the conversation + global memory.
    pub fn context(
        &self,
        conversation_id: &str,
        message_limit: usize,
    ) -> Result<ConversationContext> {
        let conversation = self.db.require_conversation(conversation_id)?;
        let links = self.db.list_conversation_links(conversation_id)?;
        let messages = self
            .db
            .list_messages(conversation_id, Some(message_limit))?;
        let memory = self.db.list_all_memory_for(Some(conversation_id))?;
        Ok(ConversationContext {
            summary: conversation.summary.clone(),
            conversation,
            links,
            messages,
            memory,
        })
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        if query.trim().is_empty() {
            bail!("query must not be empty");
        }
        let messages = self.db.search_messages(query.trim(), limit)?;
        let mut hits = Vec::with_capacity(messages.len());
        for message in messages {
            let title = self
                .db
                .get_conversation(&message.conversation_id)?
                .map(|c| c.title)
                .unwrap_or_default();
            hits.push(SearchHit {
                message,
                conversation_title: title,
            });
        }
        Ok(hits)
    }

    pub fn update_memory(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: &str,
        content: &str,
        metadata: &serde_json::Value,
    ) -> Result<MemoryItem> {
        if key.trim().is_empty() {
            bail!("memory key must not be empty");
        }
        if scope == MemoryScope::Conversation {
            let conv = conversation_id.unwrap_or("");
            self.db.require_conversation(conv)?;
        }
        let item = self
            .memory
            .update(scope, conversation_id, key, content, metadata)?;
        let event_conv = match scope {
            MemoryScope::Global => "",
            MemoryScope::Conversation => conversation_id.unwrap_or(""),
        };
        let event_id = iris_common::new_id("evt");
        let payload = serde_json::json!({ "memory": item });
        let _ = self.db.enqueue_event(
            "memory.updated",
            event_conv,
            &payload,
            &format!("memory.updated:{event_id}"),
        )?;
        Ok(item)
    }

    pub fn pending_events(&self, limit: usize) -> Result<Vec<BridgeEvent>> {
        Ok(self.db.claim_pending_events(limit)?)
    }

    pub fn complete_event(&self, id: &str) -> Result<()> {
        Ok(self.db.complete_event(id)?)
    }

    pub fn fail_event(&self, id: &str, error: &str) -> Result<()> {
        Ok(self.db.fail_event(id, error)?)
    }

    pub fn requeue_processing_events(&self) -> Result<usize> {
        Ok(self.db.requeue_processing_events()?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationContext {
    pub conversation: Conversation,
    pub summary: Option<String>,
    pub links: Vec<ConversationLink>,
    pub messages: Vec<Message>,
    pub memory: Vec<MemoryItem>,
}
