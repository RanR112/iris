use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::Margin;
use iris_common::{
    Approval, Conversation, ConversationLink, IrisConfig, MemoryItem, MemoryScope, Message,
    ProviderDescriptor, ToolExecution,
};
use iris_core::{
    IrisCore, ProviderReport, SearchHit, SendMessageOutcome, ToolInfo, ToolRequestResult,
};
use iris_platform::CredentialStore;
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
            Self::Memory => "Memori",
            Self::Search => "Cari",
            Self::Settings => "Pengaturan",
        }
    }
}

mod approval;
mod chat;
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
    conversations: Vec<Conversation>,
    active_id: Option<String>,
    shared_id: Option<String>,
    messages: Vec<Message>,
    input: String,
    selected_provider: String,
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

    scroll_to_bottom: bool,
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
            conversations: Vec::new(),
            active_id: None,
            shared_id: None,
            messages: Vec::new(),
            input: String::new(),
            selected_provider,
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
            bridge_detail: "Belum dicek".to_string(),
            bridge_rx: None,
            bridge_action_rx: None,
            last_bridge_check: Instant::now() - Duration::from_secs(10),
            last_event_poll: Instant::now() - Duration::from_secs(10),
            scroll_to_bottom: false,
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
        }
    }

    fn toggle_share(&mut self, id: &str) {
        let result = if self.shared_id.as_deref() == Some(id) {
            self.core
                .clear_active_conversation()
                .map(|_| "Berhenti dibagikan ke MCP".to_string())
        } else {
            self.core
                .set_active_conversation(id)
                .map(|_| "Percakapan ditandai aktif untuk MCP".to_string())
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
        self.input.clear();
        self.error = None;
        self.sending_conversation = Some(conv_id.clone());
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

    fn request_selected_tool(&mut self) {
        if self.tool_busy.is_some() {
            return;
        }
        let args: serde_json::Value = match serde_json::from_str(&self.tool_args) {
            Ok(value) => value,
            Err(e) => {
                self.set_error(format!("Argumen JSON tidak valid: {e}"));
                return;
            }
        };
        let tool = self.selected_tool.clone();
        if tool.is_empty() {
            return;
        }
        let conv_id = self.active_id.clone();
        self.error = None;
        self.tool_busy = Some(format!("Menjalankan {tool}..."));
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
        self.tool_busy = Some("Memproses persetujuan...".to_string());
        let (tx, rx) = mpsc::channel();
        self.tool_rx = Some(rx);
        let core = self.core.clone();
        let id = approval_id.to_string();
        let note = if approve {
            None
        } else {
            Some("Ditolak lewat Iris Desktop".to_string())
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
            self.set_error("Minimal satu workspace root diperlukan.");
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
                self.set_notice("Konfigurasi disimpan; Iris Bridge direstart.");
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn save_credential(&mut self, provider_id: &str, api_key: &str) {
        match self.core.store_provider_credential(provider_id, api_key) {
            Ok(()) => {
                self.set_notice("API key disimpan di Windows Credential Manager.");
                self.refresh();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn remove_credential(&mut self, provider_id: &str) {
        match self.core.remove_provider_credential(provider_id) {
            Ok(()) => {
                self.set_notice("API key dihapus dari Windows Credential Manager.");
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
                    "Autostart Iris Bridge diaktifkan."
                } else {
                    "Autostart Iris Bridge dinonaktifkan."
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
                        Ok(_) => {
                            self.set_notice("Balasan diterima.");
                            self.refresh();
                        }
                        Err(e) => self.set_error(e),
                    }
                }
                Err(TryRecvError::Empty) => self.send_rx = Some(rx),
                Err(TryRecvError::Disconnected) => self.sending_conversation = None,
            }
        }

        if let Some(rx) = self.tool_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.tool_busy = None;
                    match result {
                        Ok(outcome) => {
                            let msg = match outcome.status.as_str() {
                                "pending_approval" => "Menunggu persetujuan Anda.".to_string(),
                                "success" => "Tool berhasil dijalankan.".to_string(),
                                "error" => "Tool selesai dengan error.".to_string(),
                                "denied" => "Tool ditolak oleh policy.".to_string(),
                                other => format!("Status tool: {other}"),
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
                        self.bridge_detail = format!("Iris Bridge v{version} aktif");
                    }
                    Ok(value) => {
                        self.bridge_online = false;
                        self.bridge_detail = value
                            .get("error")
                            .and_then(|v| v.as_str())
                            .unwrap_or("bridge menolak permintaan")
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
                        .unwrap_or("tanpa judul");
                    let source = event.payload["conversation"]["source"]
                        .as_str()
                        .unwrap_or("mcp");
                    notice = Some(format!("Percakapan baru dari {source}: {title}"));
                }
                "tool.approval_requested" => {
                    let tool = event.payload["approval"]["tool_name"]
                        .as_str()
                        .unwrap_or("tool");
                    notice = Some(format!("Persetujuan diperlukan untuk {tool}"));
                }
                "message.appended" => {
                    if event.payload["message"]["source"].as_str() == Some("mcp") {
                        notice = Some("Pesan baru dibagikan melalui MCP".to_string());
                    }
                }
                "conversation.summary_updated" => {
                    notice = Some("Ringkasan percakapan diperbarui".to_string());
                }
                "memory.updated" => {
                    notice = Some("Shared memory diperbarui".to_string());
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
        tracing::warn!("bridge tidak merespons shutdown; menghentikan proses iris-bridge");
        if let Some(exe) = bridge_daemon_executable() {
            if let Err(err) = iris_platform::terminate_processes_for_executable(&exe) {
                tracing::warn!(error = %err, "gagal menghentikan proses iris-bridge lama");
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
    Ok("Iris Bridge berhasil direstart dengan konfigurasi terbaru.".to_string())
}

/// Start `iris-bridge daemon` next to Iris when no bridge is listening yet.
/// The daemon is spawned hidden and detached from the UI process.
async fn ensure_bridge_daemon(pipe_name: String) {
    if iris_platform::pipe_is_available(&pipe_name) {
        return;
    }
    let Some(exe) = bridge_daemon_executable() else {
        tracing::warn!(
            "iris-bridge.exe tidak ditemukan di folder Iris; bridge tidak dijalankan otomatis"
        );
        return;
    };
    match spawn_bridge_hidden(&exe, &["daemon"]) {
        Ok(child) => {
            tracing::info!(bridge = %exe.display(), "menjalankan Iris Bridge daemon otomatis");
            drop(child);
        }
        Err(err) => {
            tracing::warn!(error = %err, "gagal menjalankan Iris Bridge daemon");
            return;
        }
    }
    for _ in 0..30 {
        if iris_platform::pipe_is_available(&pipe_name) {
            tracing::info!("Iris Bridge daemon siap");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tracing::warn!("Iris Bridge daemon belum merespons setelah 3 detik");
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
            "iris-bridge.exe tidak ditemukan di folder Iris; relay worker tidak dijalankan otomatis"
        );
        return;
    };
    if !relay_worker_token_configured() {
        tracing::warn!(
            "token worker relay belum disimpan; jalankan `iris-bridge relay store-token`"
        );
        return;
    }
    match spawn_bridge_hidden(&exe, &["relay", &relay_url]) {
        Ok(child) => {
            tracing::info!(relay_url = %relay_url, "menjalankan Iris Relay worker otomatis");
            drop(child);
        }
        Err(err) => tracing::warn!(error = %err, "gagal menjalankan Iris Relay worker"),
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

    let show = MenuItem::with_id("show", "Tampilkan Iris", true, None);
    let new_chat = MenuItem::with_id("new_chat", "Percakapan Baru", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "Keluar", true, None);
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
