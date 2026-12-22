use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{Align, Align2, Color32, CornerRadius, Layout, Margin, RichText, ScrollArea, Stroke};
use iris_common::{
    Approval, Conversation, ConversationLink, IrisConfig, MemoryItem, MemoryScope, Message,
    PermissionAction, ProviderDescriptor, Role, ToolExecution,
};
use iris_core::{
    IrisCore, ProviderReport, SearchHit, SendMessageOutcome, ToolInfo, ToolRequestResult,
};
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
            last_bridge_check: Instant::now() - Duration::from_secs(10),
            last_event_poll: Instant::now() - Duration::from_secs(10),
            scroll_to_bottom: false,
            last_message_count: 0,
        };
        let _ = app.core.recover_events();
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
                self.set_notice("Konfigurasi disimpan dan diterapkan.");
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

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("sidebar_bottom")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| self.sidebar_status(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| self.sidebar_main(ui));
    }

    fn sidebar_main(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::Image::new((self.logo.id(), egui::vec2(48.0, 48.0)))
                    .maintain_aspect_ratio(true),
            );
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(brand::APP_NAME).size(24.0).strong());
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(theme::MUTED),
                    );
                });
                ui.label(
                    RichText::new(brand::APP_TAGLINE)
                        .small()
                        .color(theme::MUTED),
                );
            });
        });
        ui.add_space(10.0);
        let new_clicked = ui
            .add_sized(
                [ui.available_width(), 36.0],
                egui::Button::new(RichText::new("+  Percakapan Baru").strong())
                    .fill(theme::ACCENT_SOFT)
                    .stroke(Stroke::new(1.0, theme::ACCENT)),
            )
            .clicked();
        if new_clicked {
            self.new_chat();
        }
        ui.add_space(6.0);
        let mut chosen_view = None;
        ui.horizontal_wrapped(|ui| {
            for view in [
                View::Chat,
                View::Tools,
                View::Memory,
                View::Search,
                View::Settings,
            ] {
                if ui
                    .selectable_label(self.view == view, view.label())
                    .clicked()
                {
                    chosen_view = Some(view);
                }
            }
        });
        if let Some(view) = chosen_view {
            self.view = view;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("PERCAKAPAN")
                .small()
                .strong()
                .color(theme::MUTED),
        );
        let conversations = self.conversations.clone();
        let active_id = self.active_id.clone();
        let shared_id = self.shared_id.clone();
        let mut clicked: Option<String> = None;
        let mut toggle: Option<String> = None;
        ScrollArea::vertical()
            .id_salt("conversation_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if conversations.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Belum ada percakapan. Mulai dengan percakapan baru.")
                            .color(theme::MUTED)
                            .small(),
                    );
                }
                for conv in &conversations {
                    let is_active = active_id.as_deref() == Some(conv.id.as_str());
                    let is_shared = shared_id.as_deref() == Some(conv.id.as_str());
                    let frame = egui::Frame::new()
                        .fill(if is_active {
                            theme::SURFACE_ALT
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(8, 6));
                    frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let title = truncate_chars(&conv.title, 26);
                            let label = egui::Label::new(
                                RichText::new(title)
                                    .color(if is_active { theme::TEXT } else { theme::MUTED })
                                    .strong(),
                            )
                            .sense(egui::Sense::click());
                            if ui.add(label).on_hover_text(&conv.title).clicked() {
                                clicked = Some(conv.id.clone());
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let star = if is_shared { "●" } else { "○" };
                                let color = if is_shared {
                                    theme::WARNING
                                } else {
                                    theme::MUTED
                                };
                                let tip = if is_shared {
                                    "Berhenti dibagikan ke MCP"
                                } else {
                                    "Jadikan percakapan aktif untuk MCP"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(star).color(color))
                                            .frame(false),
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    toggle = Some(conv.id.clone());
                                }
                            });
                        });
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                conv.source,
                                if conv.summary.is_some() {
                                    "ada ringkasan"
                                } else {
                                    "aktif"
                                }
                            ))
                            .small()
                            .color(theme::MUTED),
                        );
                    });
                }
            });
        if let Some(id) = clicked {
            self.select_conversation(&id);
        }
        if let Some(id) = toggle {
            self.toggle_share(&id);
        }
    }

    fn sidebar_status(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            let (color, label) = if self.bridge_online {
                (theme::SUCCESS, "Bridge online")
            } else {
                (theme::MUTED, "Bridge offline")
            };
            ui.label(RichText::new("●").color(color));
            ui.label(RichText::new(label).small().color(theme::TEXT))
                .on_hover_text(&self.bridge_detail);
        });
        if !self.approvals.is_empty() {
            ui.label(
                RichText::new(format!("! {} persetujuan menunggu", self.approvals.len()))
                    .small()
                    .color(theme::WARNING),
            );
        }
        if let Some(busy) = &self.tool_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(busy).small().color(theme::MUTED));
            });
        }
        if let Some((notice, at)) = &self.notice
            && at.elapsed() < Duration::from_secs(6)
        {
            ui.label(RichText::new(notice).small().color(theme::ACCENT));
        }
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        let active_conv = self
            .active_id
            .as_deref()
            .and_then(|id| self.conversations.iter().find(|c| c.id == id).cloned());
        let is_shared = self
            .active_id
            .as_deref()
            .is_some_and(|id| self.shared_id.as_deref() == Some(id));
        let providers = self.providers.clone();
        let selected_provider = self.selected_provider.clone();
        let mut toggle_share = false;
        let mut new_provider = selected_provider.clone();
        let mut close_error = false;

        ui.horizontal(|ui| {
            if self.view == View::Chat {
                ui.vertical(|ui| {
                    let title = active_conv
                        .as_ref()
                        .map(|c| c.title.clone())
                        .unwrap_or_else(|| "Iris".to_string());
                    ui.label(RichText::new(truncate_chars(&title, 60)).size(17.0).strong());
                    let (status, color) = if is_shared {
                        ("● Dibagikan sebagai conversation aktif untuk MCP", theme::WARNING)
                    } else {
                        ("Hanya tersimpan lokal di Iris", theme::MUTED)
                    };
                    ui.label(RichText::new(status).small().color(color));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.active_id.is_some() {
                        let label = if is_shared { "● Dibagikan" } else { "○ Bagikan ke MCP" };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label))
                                    .fill(if is_shared { theme::ACCENT_SOFT } else { theme::SURFACE }),
                            )
                            .on_hover_text("Claude/MCP hanya bisa membaca percakapan yang ditandai aktif lewat get_active_conversation")
                            .clicked()
                        {
                            toggle_share = true;
                        }
                    }
                    ui.add_space(6.0);
                    egui::ComboBox::from_id_salt("provider_select")
                        .selected_text(if selected_provider == "auto" {
                            "Auto (routing cerdas)".to_string()
                        } else {
                            providers
                                .iter()
                                .find(|p| p.id == selected_provider)
                                .map(|p| p.name.clone())
                                .unwrap_or_else(|| selected_provider.clone())
                        })
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut new_provider,
                                "auto".to_string(),
                                "Auto (routing cerdas)".to_string(),
                            );
                            for p in &providers {
                                ui.selectable_value(
                                    &mut new_provider,
                                    p.id.clone(),
                                    format!("{} · {}", p.name, p.status),
                                );
                            }
                        });
                    ui.label(RichText::new("Provider").small().color(theme::MUTED));
                });
            } else {
                ui.vertical(|ui| {
                    let heading = match self.view {
                        View::Tools => "Tools & Aktivitas",
                        View::Memory => "Memori & Tautan",
                        View::Search => "Pencarian Global",
                        View::Settings => "Pengaturan",
                        View::Chat => "Chat",
                    };
                    ui.label(RichText::new(heading).size(17.0).strong());
                    ui.label(
                        RichText::new("Semua aksi melewati permission manager yang sama")
                            .small()
                            .color(theme::MUTED),
                    );
                });
            }
        });

        if new_provider != self.selected_provider {
            let previous = self.selected_provider.clone();
            self.selected_provider = new_provider.clone();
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
                        &new_provider,
                        Some("Provider dipilih lewat Iris Desktop"),
                    ) {
                        Ok(outcome) => self.set_notice(format!(
                            "Handoff {} → {} tercatat (event {}).",
                            outcome.from_provider.as_deref().unwrap_or("?"),
                            outcome.to_provider,
                            outcome.event_id
                        )),
                        Err(e) => self.set_error(e),
                    }
                }
            }
        }
        if toggle_share && let Some(id) = self.active_id.clone() {
            self.toggle_share(&id);
        }

        if let Some(err) = self.error.clone() {
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(62, 28, 34))
                .stroke(Stroke::new(1.0, theme::DANGER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("! {err}")).color(theme::TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Tutup").clicked() {
                                close_error = true;
                            }
                        });
                    });
                });
        }
        if close_error {
            self.error = None;
        }
    }

    fn chat(&mut self, ui: &mut egui::Ui) {
        let mut send = false;
        egui::Panel::bottom("composer")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| {
                let is_sending = self.sending_conversation.is_some();
                egui::Frame::new()
                    .fill(theme::INPUT_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!is_sending, |ui| {
                            let resp = ui.add(
                                egui::TextEdit::multiline(&mut self.input)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY)
                                    .frame(egui::Frame::new())
                                    .hint_text(
                                        "Tulis pesan... (Enter untuk kirim, Shift+Enter untuk baris baru)",
                                    ),
                            );
                            if resp.has_focus()
                                && ui.input(|i| {
                                    i.key_pressed(egui::Key::Enter) && !i.modifiers.shift
                                })
                            {
                                send = true;
                            }
                        });
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if is_sending {
                        ui.spinner();
                        ui.label(RichText::new("Iris sedang menyiapkan balasan...").small().color(theme::MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_send = !is_sending && !self.input.trim().is_empty();
                        if ui
                            .add_enabled(
                                can_send,
                                egui::Button::new(RichText::new("Kirim").strong())
                                    .fill(theme::ACCENT)
                                    .stroke(Stroke::NONE),
                            )
                            .clicked()
                        {
                            send = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                let active = self.active_id.clone();
                let messages = self.messages.clone();
                if active.is_none() || messages.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() * 0.13);
                        ui.add(
                            egui::Image::new((self.logo.id(), egui::vec2(124.0, 124.0)))
                                .maintain_aspect_ratio(true),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(brand::APP_NAME)
                                .size(34.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Satu ruang kerja untuk banyak AI agent")
                                .size(15.0)
                                .color(theme::MUTED),
                        );
                        ui.add_space(18.0);
                        egui::Frame::new()
                            .fill(theme::SURFACE)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.set_max_width(520.0);
                                ui.label(
                                    RichText::new("Mulai percakapan baru di kiri, pilih provider di kanan atas, lalu tulis pesan.")
                                        .color(theme::TEXT),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Klik tombol 'Bagikan ke MCP' pada percakapan bila ingin membaginya secara eksplisit ke Claude/MCP. Provider 'Iris Echo' bekerja offline untuk menguji alur chat.")
                                        .color(theme::MUTED)
                                        .small(),
                                );
                            });
                    });
                } else {
                    let stick = self.scroll_to_bottom;
                    self.scroll_to_bottom = false;
                    ScrollArea::vertical()
                        .id_salt("messages")
                        .auto_shrink([false, false])
                        .stick_to_bottom(stick)
                        .show(ui, |ui| {
                            for message in &messages {
                                message_bubble(ui, message);
                                ui.add_space(8.0);
                            }
                            if self.sending_conversation.is_some() {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Iris sedang menyusun jawaban...")
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                        });
                }
            });

        if send {
            self.send_current();
        }
    }

    fn tools_view(&mut self, ui: &mut egui::Ui) {
        let tools = self.tools.clone();
        let executions = self.tool_executions.clone();
        let mut request = false;

        ScrollArea::vertical()
            .id_salt("tools_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Jalankan tool lokal melalui registry dan permission manager yang sama dengan MCP.")
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);

                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Uji tool lokal").strong());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("tool_select")
                                .selected_text(self.selected_tool.clone())
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for info in &tools {
                                        ui.selectable_value(
                                            &mut self.selected_tool,
                                            info.descriptor.name.clone(),
                                            info.descriptor.name.clone(),
                                        );
                                    }
                                });
                            let selected_info = tools
                                .iter()
                                .find(|t| t.descriptor.name == self.selected_tool);
                            if let Some(info) = selected_info {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · risk {} · policy {}",
                                        info.descriptor.category.policy_key(),
                                        info.descriptor.risk.as_str(),
                                        info.decision
                                    ))
                                    .small()
                                    .color(status_color(&info.decision)),
                                );
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.tool_args)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace)
                                .hint_text("Argumen JSON, mis. { \"path\": \"README.md\" }"),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    self.tool_busy.is_none(),
                                    egui::Button::new(RichText::new("Minta Eksekusi").strong())
                                        .fill(theme::ACCENT_SOFT)
                                        .stroke(Stroke::new(1.0, theme::ACCENT)),
                                )
                                .clicked()
                            {
                                request = true;
                            }
                            if let Some(busy) = &self.tool_busy {
                                ui.spinner();
                                ui.label(RichText::new(busy).small().color(theme::MUTED));
                            }
                        });
                    });

                ui.add_space(10.0);
                ui.label(RichText::new("TOOLS TERDAFTAR").small().strong().color(theme::MUTED));
                for info in &tools {
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&info.descriptor.name).strong().monospace());
                                ui.label(
                                    RichText::new(format!("risk {}", info.descriptor.risk.as_str()))
                                        .small()
                                        .color(risk_color(info.descriptor.risk.as_str())),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {}",
                                            info.descriptor.category.policy_key(),
                                            info.decision
                                        ))
                                        .small()
                                        .color(status_color(&info.decision)),
                                    );
                                });
                            });
                            ui.label(RichText::new(&info.descriptor.description).small().color(theme::MUTED));
                        });
                    ui.add_space(6.0);
                }

                ui.add_space(10.0);
                ui.label(RichText::new("RIWAYAT EKSEKUSI").small().strong().color(theme::MUTED));
                if executions.is_empty() {
                    ui.label(RichText::new("Belum ada eksekusi tool pada percakapan ini.").small().color(theme::MUTED));
                }
                for exec in &executions {
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&exec.tool_name).strong().monospace());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(exec.status.as_str())
                                            .small()
                                            .strong()
                                            .color(status_color(exec.status.as_str())),
                                    );
                                });
                            });
                            ui.label(
                                RichText::new(truncate_chars(&exec.arguments.to_string(), 220))
                                    .small()
                                    .monospace()
                                    .color(theme::MUTED),
                            );
                            if let Some(result) = &exec.result {
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(truncate_chars(&result.to_string(), 500))
                                            .small()
                                            .monospace()
                                            .color(theme::TEXT),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(6.0);
                }
            });

        if request {
            self.request_selected_tool();
        }
    }

    fn memory_view(&mut self, ui: &mut egui::Ui) {
        let global = self.memory_global.clone();
        let conversation = self.memory_conversation.clone();
        let links = self.conversation_links.clone();
        let active_title = self
            .active_id
            .as_deref()
            .and_then(|id| self.conversations.iter().find(|c| c.id == id))
            .map(|c| c.title.clone());
        let has_active = active_title.is_some();
        let mut save_memory = false;
        let mut delete_memory: Option<String> = None;
        let mut add_link = false;
        let mut remove_link: Option<(String, String)> = None;

        ScrollArea::vertical()
            .id_salt("memory_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Kelola memori global, memori percakapan, dan tautan percakapan secara eksplisit.")
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Memori Global ({})", global.len())).strong());
                        if global.is_empty() {
                            ui.label(RichText::new("Belum ada memori global.").small().color(theme::MUTED));
                        }
                        for item in &global {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&item.key).strong().color(theme::TEXT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Hapus").clicked() {
                                        delete_memory = Some(item.id.clone());
                                    }
                                });
                            });
                            ui.label(RichText::new(truncate_chars(&item.content, 400)).small().color(theme::MUTED));
                            ui.separator();
                        }
                    });

                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let title = active_title
                            .as_deref()
                            .map(|t| format!("Memori Percakapan · {} ({})", truncate_chars(t, 36), conversation.len()))
                            .unwrap_or_else(|| "Memori Percakapan".to_string());
                        ui.label(RichText::new(title).strong());
                        if !has_active {
                            ui.label(RichText::new("Pilih percakapan aktif terlebih dahulu.").small().color(theme::MUTED));
                        } else if conversation.is_empty() {
                            ui.label(RichText::new("Belum ada memori percakapan.").small().color(theme::MUTED));
                        }
                        for item in &conversation {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&item.key).strong().color(theme::TEXT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Hapus").clicked() {
                                        delete_memory = Some(item.id.clone());
                                    }
                                });
                            });
                            ui.label(RichText::new(truncate_chars(&item.content, 400)).small().color(theme::MUTED));
                            ui.separator();
                        }
                    });

                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Tambah / Perbarui Memori").strong());
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.memory_conversation_scope, false, "Global");
                            ui.selectable_value(
                                &mut self.memory_conversation_scope,
                                true,
                                "Percakapan aktif",
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label("Key");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.memory_key)
                                    .desired_width(260.0)
                                    .hint_text("mis. preferensi-bahasa"),
                            );
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.memory_content)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .hint_text("Isi memori yang relevan untuk konteks..."),
                        );
                        ui.add_space(6.0);
                        let can_save = !self.memory_key.trim().is_empty()
                            && !self.memory_content.trim().is_empty()
                            && (!self.memory_conversation_scope || has_active);
                        if ui
                            .add_enabled(
                                can_save,
                                egui::Button::new(RichText::new("Simpan Memori").strong())
                                    .fill(theme::ACCENT)
                                    .stroke(Stroke::NONE),
                            )
                            .clicked()
                        {
                            save_memory = true;
                        }
                    });

                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Tautan Percakapan ({})", links.len())).strong());
                        ui.label(
                            RichText::new("Tautan menghubungkan percakapan Iris dengan chat/sesi eksternal (mis. Claude) untuk sinkronisasi eksplisit.")
                                .small()
                                .color(theme::MUTED),
                        );
                        if links.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Belum ada tautan untuk percakapan aktif.").small().color(theme::MUTED));
                        }
                        for link in &links {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}",
                                        link.external_client, link.external_reference
                                    ))
                                    .monospace()
                                    .color(theme::TEXT),
                                );
                                if ui.small_button("Hapus").clicked() {
                                    remove_link = Some((
                                        link.external_client.clone(),
                                        link.external_reference.clone(),
                                    ));
                                }
                            });
                        }
                        ui.separator();
                        ui.add_enabled_ui(has_active, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Client");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.link_client)
                                        .desired_width(140.0)
                                        .hint_text("claude"),
                                );
                                ui.label("Reference");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.link_reference)
                                        .desired_width(220.0)
                                        .hint_text("chat/session id"),
                                );
                                let can_link = !self.link_client.trim().is_empty()
                                    && !self.link_reference.trim().is_empty();
                                if ui.add_enabled(can_link, egui::Button::new("Tautkan")).clicked() {
                                    add_link = true;
                                }
                            });
                        });
                    });

                ui.add_space(10.0);
                if let Some((client, reference)) = &remove_link
                    && let Some(id) = self.active_id.clone()
                {
                    match self.core.unlink_conversation(&id, client, reference) {
                        Ok(true) => {
                            self.set_notice("Tautan percakapan dihapus.");
                            self.refresh();
                        }
                        Ok(false) => self.set_notice("Tautan tidak ditemukan."),
                        Err(e) => self.set_error(e),
                    }
                }
                if add_link
                    && let Some(id) = self.active_id.clone()
                {
                    match self.core.link_conversation(
                        &id,
                        self.link_client.trim(),
                        self.link_reference.trim(),
                    ) {
                        Ok((_, true)) => {
                        self.link_reference.clear();
                        self.set_notice("Tautan percakapan ditambahkan.");
                        self.refresh();
                        }
                        Ok((_, false)) => self.set_notice("Tautan sudah ada."),
                        Err(e) => self.set_error(e),
                    }
                }
                if let Some(id) = delete_memory {
                    match self.core.delete_memory_item(&id) {
                        Ok(true) => {
                            self.set_notice("Memori dihapus.");
                            self.refresh();
                        }
                        Ok(false) => self.set_notice("Memori tidak ditemukan."),
                        Err(e) => self.set_error(e),
                    }
                }
                if save_memory {
                    let scope = if self.memory_conversation_scope {
                        MemoryScope::Conversation
                    } else {
                        MemoryScope::Global
                    };
                    let conversation_id = if scope == MemoryScope::Conversation {
                        self.active_id.clone()
                    } else {
                        None
                    };
                    match self.core.update_memory(
                        scope,
                        conversation_id.as_deref(),
                        self.memory_key.trim(),
                        self.memory_content.trim(),
                        &serde_json::json!({}),
                    ) {
                        Ok(_) => {
                            self.memory_key.clear();
                            self.memory_content.clear();
                            self.set_notice("Memori disimpan.");
                            self.refresh();
                        }
                        Err(e) => self.set_error(e),
                    }
                }
                ui.add_space(12.0);
            });
    }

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

    fn search_view(&mut self, ui: &mut egui::Ui) {
        let conversations = self.search_conversations.clone();
        let messages = self.search_messages.clone();
        let memory = self.search_memory.clone();
        let mut run = false;
        let mut open_conversation: Option<String> = None;

        ScrollArea::vertical()
            .id_salt("search_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Cari lintas judul/ringkasan percakapan, riwayat pesan, dan memori (global + percakapan).")
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(460.0)
                            .hint_text("Kata kunci pencarian..."),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        run = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cari").strong())
                                .fill(theme::ACCENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        run = true;
                    }
                });
                ui.add_space(8.0);

                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Percakapan ({})", conversations.len())).strong());
                        if conversations.is_empty() {
                            ui.label(RichText::new("Tidak ada judul/ringkasan yang cocok.").small().color(theme::MUTED));
                        }
                        for conv in &conversations {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&conv.title).strong().color(theme::TEXT));
                                ui.label(RichText::new(format!("· {}", conv.source)).small().color(theme::MUTED));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Buka").clicked() {
                                        open_conversation = Some(conv.id.clone());
                                    }
                                });
                            });
                            if let Some(summary) = &conv.summary {
                                ui.label(RichText::new(truncate_chars(summary, 220)).small().color(theme::MUTED));
                            }
                            ui.separator();
                        }
                    });

                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Pesan ({})", messages.len())).strong());
                        if messages.is_empty() {
                            ui.label(RichText::new("Tidak ada pesan yang cocok.").small().color(theme::MUTED));
                        }
                        for hit in &messages {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}",
                                        hit.conversation_title,
                                        hit.message.role.as_str()
                                    ))
                                    .strong()
                                    .color(theme::TEXT),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Buka").clicked() {
                                        open_conversation = Some(hit.message.conversation_id.clone());
                                    }
                                });
                            });
                            ui.label(RichText::new(truncate_chars(&hit.message.content, 260)).small().color(theme::MUTED));
                            ui.separator();
                        }
                    });

                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Memori ({})", memory.len())).strong());
                        if memory.is_empty() {
                            ui.label(RichText::new("Tidak ada memori yang cocok.").small().color(theme::MUTED));
                        }
                        for item in &memory {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&item.key).strong().color(theme::TEXT));
                                ui.label(
                                    RichText::new(match item.scope {
                                        MemoryScope::Global => "· global",
                                        MemoryScope::Conversation => "· percakapan",
                                    })
                                    .small()
                                    .color(theme::MUTED),
                                );
                                if let Some(conv_id) = &item.conversation_id
                                    && ui.small_button("Buka").clicked()
                                {
                                    open_conversation = Some(conv_id.clone());
                                }
                            });
                            ui.label(RichText::new(truncate_chars(&item.content, 260)).small().color(theme::MUTED));
                            ui.separator();
                        }
                    });
                ui.add_space(12.0);
            });

        if run {
            self.run_search();
        }
        if let Some(id) = open_conversation {
            self.select_conversation(&id);
            self.view = View::Chat;
        }
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut settings = self.settings.clone();
        let mut roots_text = self.roots_text.clone();
        let mut browser_domains_text = self.browser_domains_text.clone();
        let mut desktop_apps_text = self.desktop_apps_text.clone();
        let providers = self.providers.clone();
        let reports = self.provider_reports.clone();
        let mut openai_key_input = self.openai_key_input.clone();
        let mut gemini_key_input = self.gemini_key_input.clone();
        let mut save = false;
        let mut autostart_toggle = false;
        let mut save_openai_key = false;
        let mut remove_openai_key = false;
        let mut save_gemini_key = false;
        let mut remove_gemini_key = false;

        ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Perubahan permission/workspace berlaku untuk chat, MCP, dan agent sekaligus.")
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);

                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Workspace Allowlist").strong());
                        ui.label(
                            RichText::new("Satu folder per baris. Tool filesystem, terminal, dan git hanya boleh mengakses folder di bawah root ini. Path traversal ditolak.")
                                .small()
                                .color(theme::MUTED),
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut roots_text)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                    });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Permission Policy").strong());
                        ui.label(
                            RichText::new("allow = langsung jalan, ask = butuh persetujuan di desktop, deny = selalu ditolak.")
                                .small()
                                .color(theme::MUTED),
                        );
                        ui.add_space(4.0);
                        permission_row(ui, "Baca filesystem", &mut settings.permissions.filesystem_read);
                        permission_row(ui, "Tulis / hapus filesystem", &mut settings.permissions.filesystem_write);
                        permission_row(ui, "Terminal (PowerShell)", &mut settings.permissions.terminal);
                        permission_row(ui, "Git baca (status/diff)", &mut settings.permissions.git_read);
                        permission_row(ui, "Git tulis (commit)", &mut settings.permissions.git_write);
                        permission_row(ui, "Browser automation", &mut settings.permissions.browser);
                        permission_row(ui, "Desktop automation", &mut settings.permissions.desktop);
                    });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Browser & Desktop Automation").strong());
                        ui.label(
                            RichText::new("Browser memakai profil terkelola terpisah (CDP port) dan tidak pernah menyentuh profil/cookie browser pengguna. Desktop memakai Windows UI Automation.")
                                .small()
                                .color(theme::MUTED),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label("Browser executable (kosong = auto)");
                            ui.add(
                                egui::TextEdit::singleline(&mut settings.browser.executable)
                                    .desired_width(360.0)
                                    .hint_text("msedge.exe / chrome.exe"),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("CDP port");
                            ui.add(
                                egui::DragValue::new(&mut settings.browser.cdp_port)
                                    .range(1..=65535),
                            );
                            ui.checkbox(&mut settings.browser.headless, "Headless");
                            ui.label("Timeout (ms)");
                            ui.add(
                                egui::DragValue::new(&mut settings.browser.timeout_ms)
                                    .range(2000..=120000),
                            );
                        });
                        ui.label(RichText::new("Allowed domains (satu per baris; exact host, *.domain, atau * untuk semua http/https)").small().color(theme::MUTED));
                        ui.add(
                            egui::TextEdit::multiline(&mut browser_domains_text)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("Allowed desktop apps (satu executable per baris, mis. notepad.exe; * untuk semua)").small().color(theme::MUTED));
                        ui.add(
                            egui::TextEdit::multiline(&mut desktop_apps_text)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.add_space(6.0);
                        ui.label(RichText::new("Konteks & Ringkasan").strong());
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Max chars");
                            ui.add(egui::DragValue::new(&mut settings.context.max_chars).range(4000..=200000));
                            ui.label("History limit");
                            ui.add(egui::DragValue::new(&mut settings.context.history_limit).range(1..=500));
                            ui.label("Memory limit");
                            ui.add(egui::DragValue::new(&mut settings.context.memory_limit).range(0..=50));
                            ui.label("Keep recent");
                            ui.add(egui::DragValue::new(&mut settings.context.keep_recent_messages).range(1..=100));
                        });
                    });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Provider & Runtime").strong());
                        ui.horizontal(|ui| {
                            ui.label("Provider default");
                            egui::ComboBox::from_id_salt("settings_provider")
                                .selected_text(settings.active_provider.clone())
                                .width(280.0)
                                .show_ui(ui, |ui| {
                                    for p in &providers {
                                        ui.selectable_value(
                                            &mut settings.active_provider,
                                            p.id.clone(),
                                            format!("{} ({})", p.name, provider_status_label(&p.status)),
                                        );
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("OpenCode command").small().color(theme::MUTED));
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.providers.opencode_command)
                                        .desired_width(240.0),
                                );
                            });
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Codex CLI command").small().color(theme::MUTED));
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.providers.codex_command)
                                        .desired_width(240.0),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("OpenAI-compatible base URL (jalur API resmi)").small().color(theme::MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut settings.providers.openai_base_url)
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Model").small().color(theme::MUTED));
                                ui.add(egui::TextEdit::singleline(&mut settings.providers.openai_model).desired_width(220.0));
                            });
                            ui.vertical(|ui| {
                                ui.label(RichText::new("API key env var").small().color(theme::MUTED));
                                ui.add(egui::TextEdit::singleline(&mut settings.providers.openai_api_key_env).desired_width(220.0));
                            });
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("Gemini API base URL (Google AI for Developers)").small().color(theme::MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut settings.providers.gemini_base_url)
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Model").small().color(theme::MUTED));
                                ui.add(egui::TextEdit::singleline(&mut settings.providers.gemini_model).desired_width(220.0));
                            });
                            ui.vertical(|ui| {
                                ui.label(RichText::new("API key env var").small().color(theme::MUTED));
                                ui.add(egui::TextEdit::singleline(&mut settings.providers.gemini_api_key_env).desired_width(220.0));
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Iris tidak mengekstrak cookie/session web. Provider gratis hanya lewat jalur resmi yang didukung (MCP, CLI agent, atau API resmi).")
                                .small()
                                .color(theme::MUTED),
                        );
                    });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Kredensial Provider & Status").strong());
                        ui.label(
                            RichText::new("API key disimpan di Windows Credential Manager (service 'Iris'), tidak pernah ditulis ke config.toml atau SQLite. Env var tetap diprioritaskan bila diatur.")
                                .small()
                                .color(theme::MUTED),
                        );
                        ui.add_space(4.0);
                        for report in &reports {
                            let ready = report.descriptor.status == "ready";
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&report.descriptor.name).strong());
                                ui.label(
                                    RichText::new(provider_status_label(&report.descriptor.status))
                                        .small()
                                        .color(if ready { theme::SUCCESS } else { theme::MUTED }),
                                );
                                ui.label(
                                    RichText::new(format!("· auth: {}", auth_kind_label(&report.auth_kind)))
                                        .small()
                                        .color(theme::MUTED),
                                );
                            });
                            ui.label(
                                RichText::new(&report.descriptor.description)
                                    .small()
                                    .color(theme::MUTED),
                            );
                            let capabilities = report.descriptor.capabilities.join(", ");
                            let usage = if report.usage.requests > 0 {
                                format!(
                                    "Usage: {} request · {} prompt + {} completion = {} token",
                                    report.usage.requests,
                                    report.usage.prompt_tokens,
                                    report.usage.completion_tokens,
                                    report.usage.total_tokens
                                )
                            } else {
                                "Usage: belum ada data token".to_string()
                            };
                            ui.label(
                                RichText::new(format!("Kemampuan: {capabilities} · {usage}"))
                                    .small()
                                    .color(theme::MUTED),
                            );
                            if let Some(env) = &report.env_var {
                                let env_state = if report.env_configured {
                                    "terdeteksi"
                                } else {
                                    "belum diatur"
                                };
                                let cred_state = if report.credential_stored {
                                    "tersimpan"
                                } else {
                                    "belum ada"
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "Env {env}: {env_state} · Credential Manager: {cred_state}"
                                    ))
                                    .small()
                                    .color(theme::MUTED),
                                );
                            }
                            let is_openai = report.descriptor.id == "openai-compatible";
                            let is_gemini = report.descriptor.id == "google-gemini";
                            if is_openai || is_gemini {
                                let (input, save_flag, remove_flag) = if is_openai {
                                    (&mut openai_key_input, &mut save_openai_key, &mut remove_openai_key)
                                } else {
                                    (&mut gemini_key_input, &mut save_gemini_key, &mut remove_gemini_key)
                                };
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(input)
                                            .password(true)
                                            .hint_text("Tempel API key...")
                                            .desired_width(250.0),
                                    );
                                    if ui
                                        .add_enabled(
                                            !input.trim().is_empty(),
                                            egui::Button::new("Simpan ke Credential Manager"),
                                        )
                                        .clicked()
                                    {
                                        *save_flag = true;
                                    }
                                    if report.credential_stored && ui.button("Hapus").clicked() {
                                        *remove_flag = true;
                                    }
                                });
                            }
                            ui.separator();
                        }
                    });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Iris Bridge").strong());
                        ui.label(
                            RichText::new(format!(
                                "Status: {} · {}",
                                if self.bridge_online { "online" } else { "offline" },
                                self.bridge_detail
                            ))
                            .small()
                            .color(if self.bridge_online { theme::SUCCESS } else { theme::MUTED }),
                        );
                        ui.label(
                            RichText::new("Bridge adalah proses background terpisah. Jalankan `iris-bridge daemon` atau aktifkan autostart saat login Windows.")
                                .small()
                                .color(theme::MUTED),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let label = if self.autostart {
                                "[x] Autostart Iris Bridge (login Windows)"
                            } else {
                                "[ ] Autostart Iris Bridge (login Windows)"
                            };
                            if ui.button(label).clicked() {
                                autostart_toggle = true;
                            }
                        });
                        ui.separator();
                        ui.label(RichText::new("Lokasi data").small().strong().color(theme::MUTED));
                        ui.label(RichText::new(self.core.paths().data_dir.display().to_string()).small().monospace().color(theme::MUTED));
                        ui.label(RichText::new(format!("Config: {}", self.core.paths().config_path.display())).small().monospace().color(theme::MUTED));
                        ui.label(RichText::new(format!("Database: {}", self.core.paths().db_path.display())).small().monospace().color(theme::MUTED));
                    });

                ui.add_space(12.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Simpan & Terapkan").strong())
                            .fill(theme::ACCENT)
                            .stroke(Stroke::NONE),
                    )
                    .clicked()
                {
                    save = true;
                }
                ui.add_space(12.0);
            });

        self.settings = settings;
        self.roots_text = roots_text;
        self.browser_domains_text = browser_domains_text;
        self.desktop_apps_text = desktop_apps_text;
        self.openai_key_input = openai_key_input.clone();
        self.gemini_key_input = gemini_key_input.clone();
        if save {
            self.save_settings();
        }
        if save_openai_key {
            self.save_credential("openai-compatible", openai_key_input.trim());
            self.openai_key_input.clear();
        }
        if remove_openai_key {
            self.remove_credential("openai-compatible");
            self.openai_key_input.clear();
        }
        if save_gemini_key {
            self.save_credential("google-gemini", gemini_key_input.trim());
            self.gemini_key_input.clear();
        }
        if remove_gemini_key {
            self.remove_credential("google-gemini");
            self.gemini_key_input.clear();
        }
        if autostart_toggle {
            self.toggle_autostart();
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

    fn approval_modal(&mut self, ctx: &egui::Context) {
        if self.approvals.is_empty() {
            return;
        }
        let approval = self.approvals[0].clone();
        let mut decision: Option<bool> = None;
        egui::Window::new("Persetujuan Diperlukan")
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .collapsible(false)
            .resizable(false)
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("!").size(24.0).strong().color(theme::WARNING));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&approval.tool_name).strong().size(16.0));
                        ui.label(
                            RichText::new(format!(
                                "Kategori: {} · percakapan: {}",
                                approval.scope,
                                approval
                                    .conversation_id
                                    .clone()
                                    .unwrap_or_else(|| "-".to_string())
                            ))
                            .small()
                            .color(theme::MUTED),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.label("Tool berikut ingin dijalankan:");
                egui::Frame::new()
                    .fill(theme::INPUT_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    serde_json::to_string_pretty(&approval.arguments)
                                        .unwrap_or_else(|_| approval.arguments.to_string()),
                                )
                                .monospace()
                                .color(theme::TEXT),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Periksa command dan target file sebelum menyetujui.")
                        .small()
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let busy = self.tool_busy.is_some();
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(RichText::new("Setujui & Jalankan").strong())
                                .fill(Color32::from_rgb(28, 72, 54))
                                .stroke(Stroke::new(1.0, theme::SUCCESS)),
                        )
                        .clicked()
                    {
                        decision = Some(true);
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(RichText::new("Tolak").color(theme::DANGER))
                                .fill(Color32::from_rgb(64, 28, 32))
                                .stroke(Stroke::new(1.0, theme::DANGER)),
                        )
                        .clicked()
                    {
                        decision = Some(false);
                    }
                    if busy {
                        ui.spinner();
                        ui.label(RichText::new("Memproses...").small().color(theme::MUTED));
                    }
                });
                if self.approvals.len() > 1 {
                    ui.label(
                        RichText::new(format!(
                            "+{} permintaan lain menunggu",
                            self.approvals.len() - 1
                        ))
                        .small()
                        .color(theme::MUTED),
                    );
                }
            });
        if let Some(approve) = decision {
            self.decide_approval(&approval.id, approve);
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
            .default_size(280.0)
            .min_size(230.0)
            .max_size(420.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(14)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::top("topbar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(18, 12)),
            )
            .show(ui, |ui| self.topbar(ui));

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

fn provider_status_label(status: &str) -> String {
    if status == "ready" {
        "siap".to_string()
    } else if status == "not_installed" {
        "belum terpasang".to_string()
    } else if let Some(env) = status.strip_prefix("needs_api_key:") {
        format!("butuh API key ({env})")
    } else {
        status.to_string()
    }
}

fn auth_kind_label(kind: &str) -> &'static str {
    match kind {
        "none" => "tanpa akun",
        "cli" => "login CLI",
        "env" => "environment variable",
        "credential_manager" => "Windows Credential Manager",
        "missing" => "belum diatur",
        _ => "tidak diketahui",
    }
}

fn status_color(status: &str) -> Color32 {
    match status {
        "ready" | "success" | "allowed" | "executed" => theme::SUCCESS,
        "pending_approval" | "needs_approval" | "running" | "processing" | "pending" => {
            theme::WARNING
        }
        "denied" | "error" | "not_installed" | "failed" => theme::DANGER,
        other if other.starts_with("needs_api_key") => theme::WARNING,
        _ => theme::MUTED,
    }
}

fn risk_color(risk: &str) -> Color32 {
    match risk {
        "high" => theme::DANGER,
        "medium" => theme::WARNING,
        _ => theme::SUCCESS,
    }
}

fn message_bubble(ui: &mut egui::Ui, message: &Message) {
    let (fill, stroke_color, role_label, role_color) = match message.role {
        Role::User => (
            theme::USER_BUBBLE,
            theme::ACCENT,
            "Anda".to_string(),
            theme::ACCENT,
        ),
        Role::Assistant => (
            theme::ASSISTANT_BUBBLE,
            theme::BORDER,
            match &message.provider {
                Some(p) => format!("Asisten · {p}"),
                None => "Asisten".to_string(),
            },
            theme::SUCCESS,
        ),
        Role::Tool => (
            theme::TOOL_BUBBLE,
            theme::WARNING,
            "Tool".to_string(),
            theme::WARNING,
        ),
        Role::System => (
            theme::SURFACE,
            theme::MUTED,
            "Sistem".to_string(),
            theme::MUTED,
        ),
    };
    let max_w = (ui.available_width() * 0.86).max(240.0);
    let draw = |ui: &mut egui::Ui| {
        ui.set_max_width(max_w);
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_color))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_max_width((max_w - 26.0).max(120.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(role_label).small().strong().color(role_color));
                    if message.source == "mcp" {
                        ui.label(RichText::new("· via MCP").small().color(theme::MUTED));
                    }
                });
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(&message.content).color(theme::TEXT))
                        .wrap()
                        .selectable(true),
                );
            });
    };
    if message.role == Role::User {
        ui.with_layout(Layout::right_to_left(Align::TOP), draw);
    } else {
        ui.with_layout(Layout::top_down(Align::Min), draw);
    }
}

fn permission_row(ui: &mut egui::Ui, label: &str, action: &mut PermissionAction) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt(format!("perm_{label}"))
                .selected_text(permission_label(*action))
                .width(110.0)
                .show_ui(ui, |ui| {
                    for option in [
                        PermissionAction::Allow,
                        PermissionAction::Ask,
                        PermissionAction::Deny,
                    ] {
                        ui.selectable_value(action, option, permission_label(option));
                    }
                });
        });
    });
}

fn permission_label(action: PermissionAction) -> &'static str {
    match action {
        PermissionAction::Allow => "allow",
        PermissionAction::Ask => "ask",
        PermissionAction::Deny => "deny",
    }
}
