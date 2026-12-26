use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::Margin;
use iris_common::{
    Approval, ChatViewMode, ClaudeChromeProfileBinding, Conversation, ConversationLink, IrisConfig,
    MemoryItem, MemoryScope, Message, ProviderDescriptor, Role, ToolExecution,
    is_claude_panel_provider,
};
use iris_core::{
    IrisCore, ProviderReport, SearchHit, SendMessageOutcome, ToolInfo, ToolRequestResult,
};
use iris_platform::{ChromeProfileSummary, CredentialStore};
use tray_icon::TrayIcon;

use crate::{brand, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Chat,
    Tools,
    Memory,
    Search,
    Settings,
}

impl View {
    fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Tools => "Tools",
            Self::Memory => "Memory",
            Self::Search => "Search",
            Self::Settings => "Settings",
        }
    }
}

mod approval;
mod chat;
mod chat_view;
mod claude_chrome;
mod memory;
mod search;
mod settings;
mod sidebar;
mod tools;
mod topbar;

pub struct IrisApp {
    core: IrisCore,
    runtime: tokio::runtime::Runtime,
    logo: egui::TextureHandle,
    provider_logos: brand::ProviderLogos,
    conversations: Vec<Conversation>,
    active_id: Option<String>,
    shared_id: Option<String>,
    messages: Vec<Message>,
    input: String,
    selected_provider: String,
    active_tabs: HashMap<String, String>,
    unread_providers: HashSet<(String, String)>,
    pending_send: Option<chat_view::PendingSend>,
    providers: Vec<ProviderDescriptor>,
    provider_reports: Vec<ProviderReport>,
    view: View,
    openai_key_input: String,
    gemini_key_input: String,

    send_rx: Option<Receiver<Result<SendMessageOutcome, String>>>,
    sending_conversation: Option<String>,
    tool_rx: Option<Receiver<Result<ToolRequestResult, String>>>,
    tool_busy: Option<String>,

    approvals: Vec<Approval>,
    tools: Vec<ToolInfo>,
    tool_executions: Vec<ToolExecution>,
    selected_tool: String,
    tool_args: String,

    error: Option<String>,
    notice: Option<(String, Instant)>,

    settings: IrisConfig,
    roots_text: String,
    browser_domains_text: String,
    desktop_apps_text: String,
    autostart: bool,

    memory_global: Vec<MemoryItem>,
    memory_conversation: Vec<MemoryItem>,
    conversation_links: Vec<ConversationLink>,
    memory_key: String,
    memory_content: String,
    memory_conversation_scope: bool,
    link_client: String,
    link_reference: String,

    search_query: String,
    search_conversations: Vec<Conversation>,
    search_messages: Vec<SearchHit>,
    search_memory: Vec<MemoryItem>,

    preferred_provider: Option<String>,
    _tray: Option<TrayIcon>,

    bridge_online: bool,
    bridge_detail: String,
    bridge_rx: Option<Receiver<Result<serde_json::Value, String>>>,
    bridge_action_rx: Option<Receiver<Result<String, String>>>,
    last_bridge_check: Instant,
    last_event_poll: Instant,

    chrome_profiles: Vec<ChromeProfileSummary>,
    claude_profile_bindings: Vec<ClaudeChromeProfileBinding>,
    chrome_picker_open: bool,
    chrome_picker_target_slot: Option<u8>,
    chrome_picker_error: Option<String>,

    scroll_to_bottom: bool,
    scroll_to_active_tab: bool,
    last_tab_panel_width: f32,
    last_message_count: usize,
}

impl IrisApp {
    pub fn new(core: IrisCore, ctx: &egui::Context) -> Self {
        theme::configure(ctx);
        let logo = brand::load_logo_texture(ctx);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("iris-ui-worker")
            .build()
            .expect("failed to create tokio runtime for Iris UI");
        let settings = core.config().clone();
        let roots_text = settings.workspace.roots.join("\n");
        let browser_domains_text = settings.browser.allowed_domains.join("\n");
        let desktop_apps_text = settings.desktop.allowed_apps.join("\n");
        let selected_provider = core.default_provider();
        let autostart = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "IrisBridge",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let mut app = Self {
            core,
            runtime,
            logo,
            provider_logos: brand::ProviderLogos::load(ctx),
            conversations: Vec::new(),
            active_id: None,
            shared_id: None,
            messages: Vec::new(),
            input: String::new(),
            selected_provider,
            active_tabs: HashMap::new(),
            unread_providers: HashSet::new(),
            pending_send: None,
            providers: Vec::new(),
            provider_reports: Vec::new(),
            view: View::Chat,
            openai_key_input: String::new(),
            gemini_key_input: String::new(),
            send_rx: None,
            sending_conversation: None,
            tool_rx: None,
            tool_busy: None,
            approvals: Vec::new(),
            tools: Vec::new(),
            tool_executions: Vec::new(),
            selected_tool: "fs.read_file".to_string(),
            tool_args: "{\n  \"path\": \"\"\n}".to_string(),
            error: None,
            notice: None,
            settings,
            roots_text,
            browser_domains_text,
            desktop_apps_text,
            autostart,
            memory_global: Vec::new(),
            memory_conversation: Vec::new(),
            conversation_links: Vec::new(),
            memory_key: String::new(),
            memory_content: String::new(),
            memory_conversation_scope: false,
            link_client: String::new(),
            link_reference: String::new(),
            search_query: String::new(),
            search_conversations: Vec::new(),
            search_messages: Vec::new(),
            search_memory: Vec::new(),
            preferred_provider: None,
            _tray: build_tray_icon(ctx),
            bridge_online: false,
            bridge_detail: "Not checked yet".to_string(),
            bridge_rx: None,
            bridge_action_rx: None,
            last_bridge_check: Instant::now() - Duration::from_secs(10),
            last_event_poll: Instant::now() - Duration::from_secs(10),
            chrome_profiles: Vec::new(),
            claude_profile_bindings: Vec::new(),
            chrome_picker_open: false,
            chrome_picker_target_slot: None,
            chrome_picker_error: None,
            scroll_to_bottom: false,
            scroll_to_active_tab: false,
            last_tab_panel_width: 0.0,
            last_message_count: 0,
        };
        let _ = app.core.recover_events();
        let bridge_pipe = app.core.config().bridge.pipe_name.clone();
        let relay_url = relay_url_from_config(&app.core.config().bridge);
        app.runtime.spawn(async move {
            ensure_bridge_daemon(bridge_pipe).await;
            ensure_relay_worker(relay_url).await;
        });
        app.refresh();
        app.sync_provider_to_active_tab();
        app
    }

    fn set_error(&mut self, err: impl ToString) {
        self.error = Some(err.to_string());
    }

    fn set_notice(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    fn refresh(&mut self) {
        match self.core.list_conversations(200) {
            Ok(list) => self.conversations = list,
            Err(e) => self.set_error(e),
        }
        self.shared_id = self.core.active_conversation().ok().flatten().map(|c| c.id);
        if let Ok(bindings) = self.core.claude_chrome_profiles() {
            self.claude_profile_bindings = bindings;
        }
        if self.active_id.is_none() {
            self.active_id = self
                .shared_id
                .clone()
                .or_else(|| self.conversations.first().map(|c| c.id.clone()));
        }
        if let Some(id) = &self.active_id
            && !self.conversations.iter().any(|c| &c.id == id)
        {
            self.active_id = self.conversations.first().map(|c| c.id.clone());
        }
        self.messages = match &self.active_id {
            Some(id) => self.core.messages(id, Some(500)).unwrap_or_else(|e| {
                self.error = Some(e.to_string());
                Vec::new()
            }),
            None => Vec::new(),
        };
        if self.messages.len() != self.last_message_count {
            self.last_message_count = self.messages.len();
            self.scroll_to_bottom = true;
        }
        self.clear_active_tab_unread();
        match self.core.provider_reports() {
            Ok(reports) => {
                self.providers = reports.iter().map(|r| r.descriptor.clone()).collect();
                self.provider_reports = reports;
            }
            Err(e) => {
                self.set_error(e);
                self.providers = self.core.provider_descriptors();
            }
        }
        if self.selected_provider != "auto"
            && !self
                .providers
                .iter()
                .any(|p| p.id == self.selected_provider)
        {
            self.selected_provider = self.default_ui_provider();
        }
        self.approvals = self.core.pending_approvals().unwrap_or_default();
        self.tools = self.core.list_tools();
        self.tool_executions = self
            .core
            .list_tool_executions(self.active_id.as_deref(), 50)
            .unwrap_or_default();
        self.memory_global = self
            .core
            .get_memory(MemoryScope::Global, None, None)
            .unwrap_or_default();
        self.preferred_provider = None;
        if let Some(id) = self.active_id.as_deref() {
            self.memory_conversation = self
                .core
                .get_memory(MemoryScope::Conversation, Some(id), None)
                .unwrap_or_default();
            self.conversation_links = self.core.conversation_links(id).unwrap_or_default();
            self.preferred_provider = self.core.preferred_provider(id).ok().flatten();
        } else {
            self.memory_conversation.clear();
            self.conversation_links.clear();
        }
    }

    fn default_ui_provider(&self) -> String {
        self.providers
            .iter()
            .find(|p| p.status == "ready")
            .map(|p| p.id.clone())
            .unwrap_or_else(|| self.core.default_provider())
    }

    fn chat_mode(&self, conversation_id: &str) -> ChatViewMode {
        self.conversations
            .iter()
            .find(|c| c.id == conversation_id)
            .map(|c| c.view_mode)
            .unwrap_or_default()
    }

    /// Opening the tab you are already looking at clears its unread marker.
    fn clear_active_tab_unread(&mut self) {
        if self.view != View::Chat {
            return;
        }
        let Some(conv_id) = self.active_id.clone() else {
            return;
        };
        if self.chat_mode(&conv_id) != ChatViewMode::PerProvider {
            return;
        }
        let pending = self
            .pending_send
            .as_ref()
            .filter(|p| p.conversation_id == conv_id);
        let tabs = chat_view::provider_tabs(&self.messages, pending, &conv_id);
        let stored = self.active_tabs.get(&conv_id).map(String::as_str);
        if let Some(tab) =
            chat_view::effective_active_tab(&tabs, stored, &self.messages, pending, &conv_id)
        {
            self.unread_providers.remove(&(conv_id, tab));
        }
    }

    fn set_chat_mode(&mut self, mode: ChatViewMode) {
        let Some(conv_id) = self.active_id.clone() else {
            return;
        };
        if self.chat_mode(&conv_id) == mode {
            return;
        }
        match self.core.set_chat_view_mode(&conv_id, mode) {
            Ok(updated) => {
                if let Some(existing) = self.conversations.iter_mut().find(|c| c.id == conv_id) {
                    *existing = updated;
                }
                self.scroll_to_bottom = true;
                if mode == ChatViewMode::PerProvider {
                    self.scroll_to_active_tab = true;
                    let pending = self
                        .pending_send
                        .as_ref()
                        .filter(|p| p.conversation_id == conv_id);
                    let tabs = chat_view::provider_tabs(&self.messages, pending, &conv_id);
                    // Entering the mode always focuses the provider of the last answer.
                    let tab = chat_view::default_active_tab(&self.messages, pending, &conv_id)
                        .filter(|provider| tabs.iter().any(|t| t.provider_id == *provider))
                        .or_else(|| tabs.first().map(|t| t.provider_id.clone()));
                    if let Some(tab) = tab {
                        self.active_tabs.insert(conv_id.clone(), tab.clone());
                        self.unread_providers.remove(&(conv_id, tab.clone()));
                        // Panel Claude 1-4 hanya-baca: jangan jadikan tujuan composer.
                        if !is_claude_panel_provider(&tab) {
                            self.selected_provider = tab;
                        }
                    }
                }
            }
            Err(e) => self.set_error(e),
        }
    }

    /// When opening a Per Provider chat, the composer starts on the active
    /// tab's provider so the destination matches what is being viewed.
    fn sync_provider_to_active_tab(&mut self) {
        let Some(conv_id) = self.active_id.clone() else {
            return;
        };
        if self.chat_mode(&conv_id) != ChatViewMode::PerProvider {
            return;
        }
        self.scroll_to_active_tab = true;
        let tab = {
            let pending = self
                .pending_send
                .as_ref()
                .filter(|p| p.conversation_id == conv_id);
            let tabs = chat_view::provider_tabs(&self.messages, pending, &conv_id);
            let stored = self.active_tabs.get(&conv_id).map(String::as_str);
            chat_view::effective_active_tab(&tabs, stored, &self.messages, pending, &conv_id)
        };
        if let Some(tab) = tab
            && !is_claude_panel_provider(&tab)
        {
            self.selected_provider = tab;
        }
    }

    fn activate_tab(&mut self, provider_id: &str) {
        let Some(conv_id) = self.active_id.clone() else {
            return;
        };
        self.active_tabs
            .insert(conv_id.clone(), provider_id.to_string());
        self.unread_providers
            .remove(&(conv_id, provider_id.to_string()));
        self.scroll_to_bottom = true;
        self.scroll_to_active_tab = true;
        self.change_provider(provider_id);
    }

    fn change_provider(&mut self, new_provider: &str) {
        // Panel Claude 1-4 tidak dapat dipilih, dikirimi pesan, atau di-handoff.
        if is_claude_panel_provider(new_provider) {
            return;
        }
        if new_provider == self.selected_provider {
            return;
        }
        let previous = self.selected_provider.clone();
        self.selected_provider = new_provider.to_string();
        if previous != "auto"
            && new_provider != "auto"
            && !self.messages.is_empty()
            && let Some(id) = self.active_id.clone()
        {
            let ready = self
                .providers
                .iter()
                .any(|p| p.id == new_provider && p.status == "ready");
            if ready {
                match self.core.handoff_conversation(
                    &id,
                    new_provider,
                    Some("Provider selected via Iris Desktop"),
                ) {
                    Ok(outcome) => self.set_notice(format!(
                        "Handoff {} → {} recorded (event {}).",
                        outcome.from_provider.as_deref().unwrap_or("?"),
                        outcome.to_provider,
                        outcome.event_id
                    )),
                    Err(e) => self.set_error(e),
                }
            }
        }
    }

    fn new_chat(&mut self) {
        match self.core.create_conversation("New chat", "harness") {
            Ok(conv) => {
                self.active_id = Some(conv.id);
                self.last_message_count = 0;
                self.view = View::Chat;
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn select_conversation(&mut self, id: &str) {
        if self.active_id.as_deref() != Some(id) {
            self.active_id = Some(id.to_string());
            self.last_message_count = usize::MAX;
            self.refresh();
            self.sync_provider_to_active_tab();
        }
    }

    fn toggle_share(&mut self, id: &str) {
        let result = if self.shared_id.as_deref() == Some(id) {
            self.core
                .clear_active_conversation()
                .map(|_| "Stopped sharing to MCP".to_string())
        } else {
            self.core
                .set_active_conversation(id)
                .map(|_| "Conversation marked active for MCP".to_string())
        };
        match result {
            Ok(msg) => {
                self.set_notice(msg);
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn send_current(&mut self) {
        if self.sending_conversation.is_some() {
            return;
        }
        let content = self.input.trim().to_string();
        if content.is_empty() {
            return;
        }
        if self.active_id.is_none() {
            self.new_chat();
        }
        let Some(conv_id) = self.active_id.clone() else {
            return;
        };
        let provider_id = self.selected_provider.clone();
        if is_claude_panel_provider(&provider_id) {
            return;
        }
        let resolved_provider = (provider_id != "auto").then(|| provider_id.clone());
        self.input.clear();
        self.error = None;
        self.sending_conversation = Some(conv_id.clone());
        self.pending_send = Some(chat_view::PendingSend {
            conversation_id: conv_id.clone(),
            requested_provider: provider_id.clone(),
            resolved_provider: resolved_provider.clone(),
            content: content.clone(),
            state: chat_view::PendingState::Sending,
            user_message_persisted: false,
            base_message_count: self.messages.len(),
        });
        self.scroll_to_bottom = true;
        if let Some(provider) = &resolved_provider
            && self.chat_mode(&conv_id) == ChatViewMode::PerProvider
        {
            // A newly used provider's tab appears on first send and takes focus.
            self.active_tabs.insert(conv_id.clone(), provider.clone());
            self.unread_providers
                .remove(&(conv_id.clone(), provider.clone()));
            self.scroll_to_active_tab = true;
        }
        let (tx, rx) = mpsc::channel();
        self.send_rx = Some(rx);
        let core = self.core.clone();
        self.runtime.spawn(async move {
            let result = core
                .send_message(&conv_id, &provider_id, &content, None)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    /// Retry a failed send. When the failed question is already stored, only
    /// the provider reply is regenerated (`retry_reply`) so the question is not
    /// duplicated in history.
    fn retry_current_send(&mut self) {
        if self.sending_conversation.is_some() {
            return;
        }
        let Some(pending) = self.pending_send.clone() else {
            return;
        };
        let conv_id = pending.conversation_id.clone();
        let content = pending.content.clone();
        let provider_id = pending.requested_provider.clone();
        if is_claude_panel_provider(&provider_id) {
            return;
        }
        self.error = None;
        if let Some(current) = self.pending_send.as_mut() {
            current.state = chat_view::PendingState::Sending;
        }
        self.scroll_to_bottom = true;
        self.sending_conversation = Some(conv_id.clone());
        let (tx, rx) = mpsc::channel();
        self.send_rx = Some(rx);
        let core = self.core.clone();
        self.runtime.spawn(async move {
            let last = core
                .messages(&conv_id, Some(1))
                .ok()
                .and_then(|messages| messages.into_iter().last());
            let stored = last
                .as_ref()
                .is_some_and(|m| m.role == Role::User && m.content.trim() == content.trim());
            let result = if stored {
                core.retry_reply(&conv_id, None).await
            } else {
                core.send_message(&conv_id, &provider_id, &content, None)
                    .await
            }
            .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    /// While a send is in flight, pick up the stored user message (it is
    /// persisted before the provider is called) so it appears immediately and
    /// an `auto` send reveals its resolved provider.
    fn poll_pending_user_message(&mut self) {
        let Some(pending) = self.pending_send.clone() else {
            return;
        };
        if pending.user_message_persisted
            || self.sending_conversation.as_deref() != Some(pending.conversation_id.as_str())
        {
            return;
        }
        let Ok(messages) = self.core.messages(&pending.conversation_id, Some(500)) else {
            return;
        };
        if messages.len() <= pending.base_message_count {
            return;
        }
        let Some(stored_user) = messages[pending.base_message_count..]
            .iter()
            .find(|m| m.role == Role::User && m.content.trim() == pending.content.trim())
        else {
            return;
        };
        let resolved = stored_user.provider.clone();
        if let Some(current) = self.pending_send.as_mut()
            && current.conversation_id == pending.conversation_id
        {
            current.user_message_persisted = true;
            if current.resolved_provider.is_none() {
                current.resolved_provider = resolved.clone();
            }
        }
        if self.active_id.as_deref() == Some(pending.conversation_id.as_str()) {
            if let Some(provider) = &resolved
                && self.chat_mode(&pending.conversation_id) == ChatViewMode::PerProvider
            {
                // `auto` resolved to a provider: focus its new tab while it answers.
                self.active_tabs
                    .insert(pending.conversation_id.clone(), provider.clone());
                self.unread_providers
                    .remove(&(pending.conversation_id.clone(), provider.clone()));
                self.scroll_to_active_tab = true;
            }
            self.messages = messages;
            self.last_message_count = self.messages.len();
            self.scroll_to_bottom = true;
        }
    }

    fn mark_pending_failed(&mut self, error: String) {
        let Some(pending) = self.pending_send.clone() else {
            return;
        };
        let conv_id = pending.conversation_id.clone();
        let mut resolved = pending.resolved_provider.clone();
        let mut persisted = pending.user_message_persisted;
        if let Ok(messages) = self.core.messages(&conv_id, Some(500))
            && messages.len() > pending.base_message_count
            && let Some(stored_user) = messages[pending.base_message_count..]
                .iter()
                .find(|m| m.role == Role::User && m.content.trim() == pending.content.trim())
        {
            persisted = true;
            if resolved.is_none() {
                resolved = stored_user.provider.clone();
            }
        }
        if let Some(current) = self.pending_send.as_mut()
            && current.conversation_id == conv_id
        {
            current.state = chat_view::PendingState::Failed(error);
            current.user_message_persisted = persisted;
            current.resolved_provider = resolved;
        }
        if self.active_id.as_deref() == Some(conv_id.as_str()) {
            self.refresh();
            // The inline failure card is taller than the spinner it replaces.
            self.scroll_to_bottom = true;
        }
    }

    fn request_selected_tool(&mut self) {
        if self.tool_busy.is_some() {
            return;
        }
        let args: serde_json::Value = match serde_json::from_str(&self.tool_args) {
            Ok(value) => value,
            Err(e) => {
                self.set_error(format!("Invalid JSON arguments: {e}"));
                return;
            }
        };
        let tool = self.selected_tool.clone();
        if tool.is_empty() {
            return;
        }
        let conv_id = self.active_id.clone();
        self.error = None;
        self.tool_busy = Some(format!("Running {tool}..."));
        let (tx, rx) = mpsc::channel();
        self.tool_rx = Some(rx);
        let core = self.core.clone();
        self.runtime.spawn(async move {
            let result = core
                .request_tool_execution(conv_id.as_deref(), None, &tool, &args)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    fn decide_approval(&mut self, approval_id: &str, approve: bool) {
        if self.tool_busy.is_some() {
            return;
        }
        self.error = None;
        self.tool_busy = Some("Processing approval...".to_string());
        let (tx, rx) = mpsc::channel();
        self.tool_rx = Some(rx);
        let core = self.core.clone();
        let id = approval_id.to_string();
        let note = if approve {
            None
        } else {
            Some("Rejected via Iris Desktop".to_string())
        };
        self.runtime.spawn(async move {
            let result = core
                .decide_approval(&id, approve, note.as_deref())
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    fn start_bridge_restart(&mut self, pipe_name: String, relay_url: String) {
        let (tx, rx) = mpsc::channel();
        self.bridge_action_rx = Some(rx);
        self.bridge_online = false;
        self.bridge_detail = "Restarting Iris Bridge...".to_string();
        self.runtime.spawn(async move {
            let result = restart_bridge_services(pipe_name, relay_url).await;
            let _ = tx.send(result);
        });
    }

    fn save_settings(&mut self) {
        let mut config = self.settings.clone();
        let roots: Vec<String> = self
            .roots_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        if roots.is_empty() {
            self.set_error("At least one workspace root is required.");
            return;
        }
        config.workspace.roots = roots;
        config.browser.allowed_domains = self
            .browser_domains_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        config.desktop.allowed_apps = self
            .desktop_apps_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        match self.core.apply_config(config) {
            Ok(()) => {
                self.settings = self.core.config().clone();
                self.roots_text = self.settings.workspace.roots.join("\n");
                self.browser_domains_text = self.settings.browser.allowed_domains.join("\n");
                self.desktop_apps_text = self.settings.desktop.allowed_apps.join("\n");
                let relay_url = relay_url_from_config(&self.settings.bridge);
                let pipe_name = self.settings.bridge.pipe_name.clone();
                self.start_bridge_restart(pipe_name, relay_url);
                self.set_notice("Configuration saved; Iris Bridge restarted.");
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn save_credential(&mut self, provider_id: &str, api_key: &str) {
        match self.core.store_provider_credential(provider_id, api_key) {
            Ok(()) => {
                self.set_notice("API key saved to Windows Credential Manager.");
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn remove_credential(&mut self, provider_id: &str) {
        match self.core.remove_provider_credential(provider_id) {
            Ok(()) => {
                self.set_notice("API key removed from Windows Credential Manager.");
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn toggle_autostart(&mut self) {
        let target = !self.autostart;
        let exe = match std::env::current_exe() {
            Ok(exe) => exe
                .parent()
                .map(|p| p.join("iris-bridge.exe"))
                .filter(|p| p.exists())
                .unwrap_or(exe),
            Err(e) => {
                self.set_error(e);
                return;
            }
        };
        match iris_platform::set_autostart(&exe, "daemon", target) {
            Ok(()) => {
                self.autostart = iris_platform::autostart_enabled();
                self.set_notice(if self.autostart {
                    "Iris Bridge autostart enabled."
                } else {
                    "Iris Bridge autostart disabled."
                });
            }
            Err(e) => self.set_error(e),
        }
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.send_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.sending_conversation = None;
                    match result {
                        Ok(outcome) => {
                            let conv_id = outcome.user_message.conversation_id.clone();
                            let provider_id = outcome
                                .assistant_message
                                .provider
                                .clone()
                                .unwrap_or_default();
                            if self
                                .pending_send
                                .as_ref()
                                .is_some_and(|p| p.conversation_id == conv_id)
                            {
                                self.pending_send = None;
                            }
                            self.set_notice("Reply received.");
                            self.refresh();
                            let watching_conversation = self.view == View::Chat
                                && self.active_id.as_deref() == Some(conv_id.as_str());
                            let seen = if watching_conversation {
                                if self.chat_mode(&conv_id) == ChatViewMode::Combined {
                                    // The combined timeline shows every answer as it arrives.
                                    true
                                } else {
                                    let pending = self
                                        .pending_send
                                        .as_ref()
                                        .filter(|p| p.conversation_id == conv_id);
                                    let tabs =
                                        chat_view::provider_tabs(&self.messages, pending, &conv_id);
                                    let stored = self.active_tabs.get(&conv_id).map(String::as_str);
                                    chat_view::effective_active_tab(
                                        &tabs,
                                        stored,
                                        &self.messages,
                                        pending,
                                        &conv_id,
                                    )
                                    .as_deref()
                                        == Some(provider_id.as_str())
                                }
                            } else {
                                false
                            };
                            if !provider_id.is_empty() && !seen {
                                self.unread_providers.insert((conv_id, provider_id));
                            }
                        }
                        Err(e) => self.mark_pending_failed(e),
                    }
                }
                Err(TryRecvError::Empty) => self.send_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.sending_conversation = None;
                    if self.pending_send.as_ref().is_some_and(|p| p.is_sending()) {
                        self.mark_pending_failed(
                            "The connection to the provider worker closed unexpectedly."
                                .to_string(),
                        );
                    }
                }
            }
        }
        if self.sending_conversation.is_some() {
            self.poll_pending_user_message();
        }

        if let Some(rx) = self.tool_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.tool_busy = None;
                    match result {
                        Ok(outcome) => {
                            let msg = match outcome.status.as_str() {
                                "pending_approval" => "Waiting for your approval.".to_string(),
                                "success" => "Tool completed successfully.".to_string(),
                                "error" => "Tool finished with an error.".to_string(),
                                "denied" => "Tool denied by policy.".to_string(),
                                other => format!("Tool status: {other}"),
                            };
                            self.set_notice(msg);
                            self.refresh();
                        }
                        Err(e) => self.set_error(e),
                    }
                }
                Err(TryRecvError::Empty) => self.tool_rx = Some(rx),
                Err(TryRecvError::Disconnected) => self.tool_busy = None,
            }
        }

        if let Some(rx) = self.bridge_action_rx.take() {
            match rx.try_recv() {
                Ok(Ok(message)) => {
                    self.set_notice(message);
                    self.last_bridge_check = Instant::now() - Duration::from_secs(10);
                }
                Ok(Err(e)) => {
                    self.set_error(e);
                    self.last_bridge_check = Instant::now() - Duration::from_secs(10);
                }
                Err(TryRecvError::Empty) => self.bridge_action_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
        }

        if let Some(rx) = self.bridge_rx.take() {
            match rx.try_recv() {
                Ok(result) => match result {
                    Ok(value) if value.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
                        self.bridge_online = true;
                        let version = value["data"]["version"].as_str().unwrap_or("?");
                        self.bridge_detail = format!("Iris Bridge v{version} online");
                    }
                    Ok(value) => {
                        self.bridge_online = false;
                        self.bridge_detail = value
                            .get("error")
                            .and_then(|v| v.as_str())
                            .unwrap_or("bridge rejected the request")
                            .to_string();
                    }
                    Err(e) => {
                        self.bridge_online = false;
                        self.bridge_detail = e;
                    }
                },
                Err(TryRecvError::Empty) => self.bridge_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        if self.bridge_rx.is_none() && self.last_bridge_check.elapsed() > Duration::from_secs(5) {
            self.last_bridge_check = Instant::now();
            let (tx, rx) = mpsc::channel();
            self.bridge_rx = Some(rx);
            let pipe = self.core.config().bridge.pipe_name.clone();
            self.runtime.spawn(async move {
                let result =
                    iris_platform::pipe_request(&pipe, &serde_json::json!({ "cmd": "ping" }))
                        .await
                        .map_err(|e| e.to_string());
                let _ = tx.send(result);
            });
        }

        if self.last_event_poll.elapsed() > Duration::from_millis(450) {
            self.last_event_poll = Instant::now();
            self.process_events();
        }

        if self.sending_conversation.is_some() || self.tool_rx.is_some() {
            ctx.request_repaint();
        }
    }

    fn process_events(&mut self) {
        let events = match self.core.claim_events(50) {
            Ok(events) => events,
            Err(e) => {
                self.set_error(e);
                return;
            }
        };
        if events.is_empty() {
            return;
        }
        let mut notice: Option<String> = None;
        for event in &events {
            match event.event_type.as_str() {
                "conversation.created" => {
                    let title = event.payload["conversation"]["title"]
                        .as_str()
                        .unwrap_or("untitled");
                    let source = event.payload["conversation"]["source"]
                        .as_str()
                        .unwrap_or("mcp");
                    notice = Some(format!("New conversation from {source}: {title}"));
                }
                "tool.approval_requested" => {
                    let tool = event.payload["approval"]["tool_name"]
                        .as_str()
                        .unwrap_or("tool");
                    notice = Some(format!("Approval required for {tool}"));
                }
                "message.appended" => {
                    if event.payload["message"]["source"].as_str() == Some("mcp") {
                        notice = Some("New message shared via MCP".to_string());
                    }
                }
                "conversation.summary_updated" => {
                    notice = Some("Conversation summary updated".to_string());
                }
                "memory.updated" => {
                    notice = Some("Shared memory updated".to_string());
                }
                _ => {}
            }
            let _ = self.core.complete_event(&event.id);
        }
        if let Some(text) = notice {
            self.set_notice(text);
        }
        self.refresh();
    }

    // -----------------------------------------------------------------------
    // Rendering
    // -----------------------------------------------------------------------

    fn run_search(&mut self) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            self.search_conversations.clear();
            self.search_messages.clear();
            self.search_memory.clear();
            return;
        }
        match self.core.search_conversations(&query, 20) {
            Ok(list) => self.search_conversations = list,
            Err(e) => {
                self.set_error(e);
                self.search_conversations.clear();
            }
        }
        match self.core.search_history(&query, 40) {
            Ok(list) => self.search_messages = list,
            Err(e) => {
                self.set_error(e);
                self.search_messages.clear();
            }
        }
        match self.core.search_memory(&query, 20) {
            Ok(list) => self.search_memory = list,
            Err(e) => {
                self.set_error(e);
                self.search_memory.clear();
            }
        }
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            match event.id.0.as_str() {
                "show" => focus_main_window(ctx),
                "new_chat" => {
                    self.new_chat();
                    focus_main_window(ctx);
                }
                "quit" => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
        }
        while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
            if matches!(event, tray_icon::TrayIconEvent::Click { .. }) {
                focus_main_window(ctx);
            }
        }
    }
}

impl eframe::App for IrisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_tray(&ctx);
        self.poll_background(&ctx);

        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(264.0)
            .min_size(230.0)
            .max_size(380.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(theme::SP_3 as i8)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::top("topbar")
            .resizable(false)
            .exact_size(52.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| self.topbar(ui));

        if self.error.is_some() {
            egui::Panel::top("error_banner")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG)
                        .inner_margin(Margin::symmetric(18, 0)),
                )
                .show(ui, |ui| self.error_banner(ui));
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| match self.view {
                View::Chat => self.chat(ui),
                View::Tools => self.tools_view(ui),
                View::Memory => self.memory_view(ui),
                View::Search => self.search_view(ui),
                View::Settings => self.settings_view(ui),
            });

        self.chrome_profile_picker_modal(&ctx);
        self.approval_modal(&ctx);
        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

fn bridge_daemon_executable() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bridge = exe.parent()?.join("iris-bridge.exe");
    bridge.is_file().then_some(bridge)
}

fn spawn_bridge_hidden(
    exe: &std::path::Path,
    args: &[&str],
) -> std::io::Result<std::process::Child> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
}

fn relay_url_from_config(bridge: &iris_common::BridgeConfig) -> String {
    let configured = bridge.relay_url.trim();
    if !configured.is_empty() {
        return configured.to_string();
    }
    std::env::var("IRIS_RELAY_URL")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Ask background bridge processes to shut down, wait until their control
/// pipes close, then start fresh daemon + relay worker processes that load the
/// latest `config.toml`. If an older bridge build does not understand the
/// `shutdown` command, fall back to terminating matching processes.
async fn restart_bridge_services(pipe_name: String, relay_url: String) -> Result<String, String> {
    let control_pipe = format!("{pipe_name}_relay");
    for pipe in [&pipe_name, &control_pipe] {
        if iris_platform::pipe_is_available(pipe) {
            let _ =
                iris_platform::pipe_request(pipe, &serde_json::json!({ "cmd": "shutdown" })).await;
        }
    }
    let mut stopped = false;
    for _ in 0..30 {
        if !iris_platform::pipe_is_available(&pipe_name)
            && !iris_platform::pipe_is_available(&control_pipe)
        {
            stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !stopped {
        tracing::warn!("bridge did not respond to shutdown; stopping iris-bridge process");
        if let Some(exe) = bridge_daemon_executable() {
            if let Err(err) = iris_platform::terminate_processes_for_executable(&exe) {
                tracing::warn!(error = %err, "failed to stop old iris-bridge process");
            }
            for _ in 0..30 {
                let still_running = iris_platform::process_ids_for_executable(&exe)
                    .map(|pids| !pids.is_empty())
                    .unwrap_or(false);
                if !still_running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
    // Give the old single-instance mutex and pipe handles a moment to release.
    tokio::time::sleep(Duration::from_millis(250)).await;
    ensure_bridge_daemon(pipe_name).await;
    ensure_relay_worker(relay_url).await;
    Ok("Iris Bridge restarted with the latest configuration.".to_string())
}

/// Start `iris-bridge daemon` next to Iris when no bridge is listening yet.
/// The daemon is spawned hidden and detached from the UI process.
async fn ensure_bridge_daemon(pipe_name: String) {
    if iris_platform::pipe_is_available(&pipe_name) {
        return;
    }
    let Some(exe) = bridge_daemon_executable() else {
        tracing::warn!(
            "iris-bridge.exe not found in the Iris folder; bridge was not started automatically"
        );
        return;
    };
    match spawn_bridge_hidden(&exe, &["daemon"]) {
        Ok(child) => {
            tracing::info!(bridge = %exe.display(), "starting Iris Bridge daemon automatically");
            drop(child);
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to start Iris Bridge daemon");
            return;
        }
    }
    for _ in 0..30 {
        if iris_platform::pipe_is_available(&pipe_name) {
            tracing::info!("Iris Bridge daemon ready");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tracing::warn!("Iris Bridge daemon did not respond after 3 seconds");
}

fn relay_worker_token_configured() -> bool {
    if std::env::var("IRIS_RELAY_WORKER_TOKEN")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    iris_platform::WindowsCredentialStore::default()
        .get(&iris_platform::relay_worker_token_entry())
        .ok()
        .flatten()
        .is_some_and(|token| !token.trim().is_empty())
}

/// Start `iris-bridge relay <url>` hidden when a relay URL is configured.
/// A named mutex inside the worker makes duplicate launches exit quietly.
async fn ensure_relay_worker(relay_url: String) {
    let relay_url = relay_url.trim().to_string();
    if relay_url.is_empty() {
        return;
    }
    let Some(exe) = bridge_daemon_executable() else {
        tracing::warn!(
            "iris-bridge.exe not found in the Iris folder; relay worker was not started automatically"
        );
        return;
    };
    if !relay_worker_token_configured() {
        tracing::warn!("relay worker token is not stored yet; run `iris-bridge relay store-token`");
        return;
    }
    match spawn_bridge_hidden(&exe, &["relay", &relay_url]) {
        Ok(child) => {
            tracing::info!(relay_url = %relay_url, "starting Iris Relay worker automatically");
            drop(child);
        }
        Err(err) => tracing::warn!(error = %err, "failed to start Iris Relay worker"),
    }
}

fn focus_main_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

fn build_tray_icon(ctx: &egui::Context) -> Option<TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id("show", "Show Iris", true, None);
    let new_chat = MenuItem::with_id("new_chat", "New Chat", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&show, &new_chat, &separator, &quit])
        .ok()?;

    let repaint_ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |_| repaint_ctx.request_repaint())));
    let repaint_ctx = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |_| repaint_ctx.request_repaint()));

    let icon = tray_icon::Icon::from_rgba(brand::icon_rgba(32), 32, 32).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .with_tooltip("Iris - Universal AI Harness")
        .build()
        .ok()
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn truncate_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}
