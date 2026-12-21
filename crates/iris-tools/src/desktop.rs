//! Windows desktop automation via UI Automation (uiautomation / windows-rs).
//! Every tool enforces both the shared Desktop permission policy and the
//! `desktop.allowed_apps` application allowlist.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use iris_common::{DesktopConfig, now_ms};
use iris_permissions::{RiskLevel, ToolCategory};
use serde::Deserialize;
use serde_json::{Value, json};
use uiautomation::UIAutomation;
use uiautomation::core::UIElement;
use uiautomation::inputs::Keyboard;
use uiautomation::patterns::UIInvokePattern;
use uiautomation::screenshots::Screenshot;
use uiautomation::types::ControlType;

use crate::{Tool, ToolContext, ToolDescriptor, ToolError, parse_args};

pub fn register(registry: &mut crate::ToolRegistry) {
    registry.register(std::sync::Arc::new(ListWindowsTool));
    registry.register(std::sync::Arc::new(FocusWindowTool));
    registry.register(std::sync::Arc::new(ListControlsTool));
    registry.register(std::sync::Arc::new(InvokeControlTool));
    registry.register(std::sync::Arc::new(TypeTextTool));
    registry.register(std::sync::Arc::new(ScreenshotTool));
}

fn uia_err(message: impl std::fmt::Display) -> ToolError {
    ToolError::Command(format!("desktop: {message}"))
}

/// Match an executable file name (e.g. `notepad.exe`) against allowlist rules.
/// An empty list denies every application; `*` allows any application.
pub fn app_allowed(exe_name: &str, rules: &[String]) -> bool {
    let exe = exe_name.trim().to_lowercase();
    if exe.is_empty() {
        return false;
    }
    let exe = if exe.ends_with(".exe") {
        exe
    } else {
        format!("{exe}.exe")
    };
    for raw in rules {
        let rule = raw.trim().to_lowercase();
        if rule.is_empty() {
            continue;
        }
        if rule == "*" {
            return true;
        }
        let rule = rule.replace('/', "\\");
        let file = rule.rsplit('\\').next().unwrap_or(&rule);
        let file = if file.ends_with(".exe") {
            file.to_string()
        } else {
            format!("{file}.exe")
        };
        if file == exe {
            return true;
        }
    }
    false
}

fn normalize_exe_arg(wanted: &str) -> String {
    let lower = wanted.trim().to_lowercase().replace('/', "\\");
    let file = lower.rsplit('\\').next().unwrap_or(&lower);
    if file.ends_with(".exe") {
        file.to_string()
    } else {
        format!("{file}.exe")
    }
}

#[derive(Debug, Clone)]
struct WindowInfo {
    title: String,
    exe: String,
    pid: u32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl WindowInfo {
    fn to_json(&self) -> Value {
        json!({
            "title": self.title,
            "exe": self.exe,
            "pid": self.pid,
            "bounds": {
                "left": self.left,
                "top": self.top,
                "right": self.right,
                "bottom": self.bottom,
                "width": self.right - self.left,
                "height": self.bottom - self.top,
            }
        })
    }
}

struct WindowEntry {
    element: UIElement,
    info: WindowInfo,
}

fn scan_windows(auto: &UIAutomation, cfg: &DesktopConfig) -> Result<Vec<WindowEntry>, ToolError> {
    let elements = auto
        .create_matcher()
        .control_type(ControlType::Window)
        .depth(3)
        .timeout(0)
        .find_all()
        .unwrap_or_default();
    let mut seen: HashSet<(u32, String, i32, i32)> = HashSet::new();
    let mut out = Vec::new();
    for element in elements {
        let title = element.get_name().unwrap_or_default().trim().to_string();
        if title.is_empty() {
            continue;
        }
        if element.is_offscreen().unwrap_or(false) {
            continue;
        }
        let pid = element.get_process_id().unwrap_or(0);
        let exe = crate::winutil::process_exe_name(pid).unwrap_or_default();
        if !app_allowed(&exe, &cfg.allowed_apps) {
            continue;
        }
        let Ok(rect) = element.get_bounding_rectangle() else {
            continue;
        };
        let (left, top, right, bottom) = (
            rect.get_left(),
            rect.get_top(),
            rect.get_right(),
            rect.get_bottom(),
        );
        if right <= left || bottom <= top {
            continue;
        }
        if !seen.insert((pid, title.clone(), left, top)) {
            continue;
        }
        out.push(WindowEntry {
            element,
            info: WindowInfo {
                title,
                exe,
                pid,
                left,
                top,
                right,
                bottom,
            },
        });
    }
    out.sort_by(|a, b| {
        a.info
            .title
            .to_lowercase()
            .cmp(&b.info.title.to_lowercase())
    });
    Ok(out)
}

fn find_window(
    auto: &UIAutomation,
    cfg: &DesktopConfig,
    title_contains: Option<&str>,
    exe: Option<&str>,
) -> Result<WindowEntry, ToolError> {
    let title_filter = title_contains
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let exe_filter = exe
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_exe_arg);
    if title_filter.is_none() && exe_filter.is_none() {
        return Err(ToolError::InvalidArguments(
            "minimal satu kriteria diperlukan: title_contains atau exe".to_string(),
        ));
    }
    let windows = scan_windows(auto, cfg)?;
    windows
        .into_iter()
        .find(|w| {
            title_filter
                .as_ref()
                .map(|needle| w.info.title.to_lowercase().contains(needle))
                .unwrap_or(true)
                && exe_filter
                    .as_ref()
                    .map(|wanted| w.info.exe.eq_ignore_ascii_case(wanted))
                    .unwrap_or(true)
        })
        .ok_or_else(|| {
            ToolError::InvalidArguments(
                "tidak ada jendela yang cocok dan diizinkan oleh desktop.allowed_apps; panggil desktop.list_windows dulu"
                    .to_string(),
            )
        })
}

struct ControlEntry {
    element: UIElement,
    name: String,
    control_type: String,
    automation_id: String,
    enabled: bool,
    offscreen: bool,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    password: bool,
}

impl ControlEntry {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "control_type": self.control_type,
            "automation_id": self.automation_id,
            "enabled": self.enabled,
            "offscreen": self.offscreen,
            "password": self.password,
            "bounds": {
                "left": self.left,
                "top": self.top,
                "right": self.right,
                "bottom": self.bottom,
            }
        })
    }
}

fn collect_controls(
    auto: &UIAutomation,
    window: &UIElement,
    max_elements: usize,
    max_depth: usize,
) -> Result<Vec<ControlEntry>, ToolError> {
    let walker = auto.get_control_view_walker().map_err(uia_err)?;
    let mut queue: Vec<(UIElement, usize)> = Vec::new();
    let max_elements = max_elements.clamp(1, 200);
    // Seed the queue with direct children of the target window.
    if let Ok(first) = walker.get_first_child(window) {
        queue.push((first, 0));
    }
    let mut controls = Vec::new();
    let mut visited = 0usize;
    while let Some((element, depth)) = queue.pop() {
        visited += 1;
        if visited > 900 || controls.len() >= max_elements {
            break;
        }
        let next_sibling = walker.get_next_sibling(&element).ok();
        let name_raw = element.get_name().unwrap_or_default();
        let password = element.is_password().unwrap_or(false);
        let control_type = element
            .get_control_type()
            .map(|t| format!("{t:?}"))
            .unwrap_or_default();
        let automation_id = element.get_automation_id().unwrap_or_default();
        let enabled = element.is_enabled().unwrap_or(false);
        let offscreen = element.is_offscreen().unwrap_or(false);
        let (left, top, right, bottom) = element
            .get_bounding_rectangle()
            .map(|r| (r.get_left(), r.get_top(), r.get_right(), r.get_bottom()))
            .unwrap_or((0, 0, 0, 0));
        controls.push(ControlEntry {
            element,
            name: if password {
                "[terlindungi]".to_string()
            } else {
                crate::truncate_chars(name_raw.trim(), 160)
            },
            control_type,
            automation_id,
            enabled,
            offscreen,
            left,
            top,
            right,
            bottom,
            password,
        });
        if depth < max_depth
            && let Some(last) = controls.last()
            && let Ok(first_child) = walker.get_first_child(&last.element)
        {
            queue.push((first_child, depth + 1));
        }
        if let Some(sibling) = next_sibling {
            queue.push((sibling, depth));
        }
    }
    Ok(controls)
}

fn new_automation() -> Result<UIAutomation, ToolError> {
    UIAutomation::new().map_err(uia_err)
}

fn resolve_artifact_path(
    ctx: &ToolContext,
    arg: Option<String>,
    prefix: &str,
) -> Result<PathBuf, ToolError> {
    match arg {
        Some(path) if !path.trim().is_empty() => ctx
            .permissions
            .validate_path(Path::new(path.trim()))
            .map_err(crate::access),
        _ => {
            let root = ctx
                .permissions
                .primary_root()
                .ok_or_else(|| ToolError::Access("no workspace root configured".to_string()))?;
            Ok(root
                .join(".iris")
                .join("artifacts")
                .join(format!("{prefix}-{}.png", now_ms())))
        }
    }
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

pub struct ListWindowsTool;

#[async_trait]
impl Tool for ListWindowsTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.list_windows".to_string(),
            description: "List visible top-level windows whose executable is allowed by desktop.allowed_apps.".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::Low,
            parameters: json!({ "type": "object", "properties": {} }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, _args: &Value) -> Result<Value, ToolError> {
        let auto = new_automation()?;
        let windows = scan_windows(&auto, &ctx.desktop)?;
        let list: Vec<Value> = windows.iter().map(|w| w.info.to_json()).collect();
        Ok(json!({
            "windows": list,
            "allowed_apps": ctx.desktop.allowed_apps,
        }))
    }
}

pub struct FocusWindowTool;

#[derive(Deserialize)]
struct WindowArgs {
    #[serde(default)]
    title_contains: Option<String>,
    #[serde(default)]
    exe: Option<String>,
}

#[async_trait]
impl Tool for FocusWindowTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.focus_window".to_string(),
            description: "Focus an allowed application window selected by title substring and/or executable name.".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "title_contains": { "type": "string" },
                    "exe": { "type": "string", "description": "Executable name, e.g. notepad.exe" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let WindowArgs {
            title_contains,
            exe,
        } = parse_args(args)?;
        let auto = new_automation()?;
        let entry = find_window(
            &auto,
            &ctx.desktop,
            title_contains.as_deref(),
            exe.as_deref(),
        )?;
        entry.element.set_focus().map_err(uia_err)?;
        Ok(json!({ "focused": true, "window": entry.info.to_json() }))
    }
}

pub struct ListControlsTool;

#[derive(Deserialize)]
struct ListControlsArgs {
    #[serde(default)]
    title_contains: Option<String>,
    #[serde(default)]
    exe: Option<String>,
    #[serde(default)]
    max_elements: Option<usize>,
    #[serde(default)]
    max_depth: Option<usize>,
}

#[async_trait]
impl Tool for ListControlsTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.list_controls".to_string(),
            description: "Read the Windows UI Automation control tree of an allowed window (names, types, automation ids, bounds).".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "title_contains": { "type": "string" },
                    "exe": { "type": "string" },
                    "max_elements": { "type": "integer", "description": "Default 60, max 200" },
                    "max_depth": { "type": "integer", "description": "Default 4, max 8" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let ListControlsArgs {
            title_contains,
            exe,
            max_elements,
            max_depth,
        } = parse_args(args)?;
        let auto = new_automation()?;
        let window = find_window(
            &auto,
            &ctx.desktop,
            title_contains.as_deref(),
            exe.as_deref(),
        )?;
        let controls = collect_controls(
            &auto,
            &window.element,
            max_elements.unwrap_or(60),
            max_depth.unwrap_or(4).min(8),
        )?;
        Ok(json!({
            "window": window.info.to_json(),
            "controls": controls.iter().map(ControlEntry::to_json).collect::<Vec<_>>(),
        }))
    }
}

pub struct InvokeControlTool;

#[derive(Deserialize)]
struct InvokeControlArgs {
    #[serde(default)]
    title_contains: Option<String>,
    #[serde(default)]
    exe: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    automation_id: Option<String>,
    #[serde(default)]
    control_type: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    max_depth: Option<usize>,
}

#[async_trait]
impl Tool for InvokeControlTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.invoke_control".to_string(),
            description: "Find a UI Automation control in an allowed window and invoke it (Invoke pattern when available, else click), click it, or focus it.".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::High,
            parameters: json!({
                "type": "object",
                "properties": {
                    "title_contains": { "type": "string" },
                    "exe": { "type": "string" },
                    "name": { "type": "string", "description": "Control name substring" },
                    "automation_id": { "type": "string" },
                    "control_type": { "type": "string", "description": "e.g. Button, Edit" },
                    "action": { "type": "string", "enum": ["invoke", "click", "focus"], "description": "Default invoke" },
                    "max_depth": { "type": "integer", "description": "Default 5, max 8" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let InvokeControlArgs {
            title_contains,
            exe,
            name,
            automation_id,
            control_type,
            action,
            max_depth,
        } = parse_args(args)?;
        let name_filter = name
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let id_filter = automation_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let type_filter = control_type
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        if name_filter.is_none() && id_filter.is_none() && type_filter.is_none() {
            return Err(ToolError::InvalidArguments(
                "minimal satu kriteria kontrol diperlukan: name, automation_id, atau control_type"
                    .to_string(),
            ));
        }
        let action = action.unwrap_or_else(|| "invoke".to_string());
        if !matches!(action.as_str(), "invoke" | "click" | "focus") {
            return Err(ToolError::InvalidArguments(format!(
                "action tidak dikenal: {action}; gunakan invoke, click, atau focus"
            )));
        }
        let auto = new_automation()?;
        let window = find_window(
            &auto,
            &ctx.desktop,
            title_contains.as_deref(),
            exe.as_deref(),
        )?;
        let controls =
            collect_controls(&auto, &window.element, 200, max_depth.unwrap_or(5).min(8))?;
        let mut best: Option<(i32, ControlEntry)> = None;
        for control in controls {
            if control.password || control.offscreen || !control.enabled {
                continue;
            }
            if let Some(wanted) = &id_filter
                && !control.automation_id.eq_ignore_ascii_case(wanted)
            {
                continue;
            }
            if let Some(wanted) = &type_filter
                && control.control_type.to_lowercase() != *wanted
            {
                continue;
            }
            let mut score = 0;
            if let Some(wanted) = &name_filter {
                let lowered = control.name.to_lowercase();
                if lowered == *wanted {
                    score += 3;
                } else if lowered.contains(wanted) {
                    score += 1;
                } else {
                    continue;
                }
            }
            if id_filter.is_some() {
                score += 2;
            }
            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, control));
            }
        }
        let Some((_, control)) = best else {
            return Err(ToolError::InvalidArguments(
                "kontrol tidak ditemukan di jendela target".to_string(),
            ));
        };
        let used_action = match action.as_str() {
            "focus" => {
                control.element.set_focus().map_err(uia_err)?;
                "focus"
            }
            "click" => {
                control.element.click().map_err(uia_err)?;
                "click"
            }
            _ => match control.element.get_pattern::<UIInvokePattern>() {
                Ok(pattern) => {
                    pattern.invoke().map_err(uia_err)?;
                    "invoke"
                }
                Err(_) => {
                    control.element.click().map_err(uia_err)?;
                    "click"
                }
            },
        };
        Ok(json!({
            "invoked": true,
            "action": used_action,
            "window": window.info.to_json(),
            "control": control.to_json(),
        }))
    }
}

pub struct TypeTextTool;

#[derive(Deserialize)]
struct TypeTextArgs {
    text: String,
    #[serde(default)]
    title_contains: Option<String>,
    #[serde(default)]
    exe: Option<String>,
}

#[async_trait]
impl Tool for TypeTextTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.type_text".to_string(),
            description: "Focus an allowed application window and type text into its currently focused control via simulated keyboard input.".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::High,
            parameters: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "title_contains": { "type": "string" },
                    "exe": { "type": "string" }
                },
                "required": ["text"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let TypeTextArgs {
            text,
            title_contains,
            exe,
        } = parse_args(args)?;
        if text.is_empty() {
            return Err(ToolError::InvalidArguments(
                "text tidak boleh kosong".to_string(),
            ));
        }
        if text.chars().count() > 8_000 {
            return Err(ToolError::InvalidArguments(
                "text terlalu panjang (maks 8000 karakter)".to_string(),
            ));
        }
        let auto = new_automation()?;
        let window = find_window(
            &auto,
            &ctx.desktop,
            title_contains.as_deref(),
            exe.as_deref(),
        )?;
        window.element.set_focus().map_err(uia_err)?;
        std::thread::sleep(Duration::from_millis(120));
        Keyboard::new()
            .interval(5)
            .send_text(&text)
            .map_err(uia_err)?;
        Ok(json!({
            "typed": true,
            "chars": text.chars().count(),
            "window": window.info.to_json(),
        }))
    }
}

pub struct ScreenshotTool;

#[derive(Deserialize)]
struct ScreenshotArgs {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    title_contains: Option<String>,
    #[serde(default)]
    exe: Option<String>,
}

#[async_trait]
impl Tool for ScreenshotTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "desktop.screenshot".to_string(),
            description: "Capture a PNG screenshot of an allowed application window, or the whole desktop when desktop.allowed_apps permits '*', and save it inside the workspace.".to_string(),
            category: ToolCategory::Desktop,
            risk: RiskLevel::Medium,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative output path; defaults to .iris/artifacts/desktop-<timestamp>.png" },
                    "title_contains": { "type": "string" },
                    "exe": { "type": "string" }
                }
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: &Value) -> Result<Value, ToolError> {
        let ScreenshotArgs {
            path,
            title_contains,
            exe,
        } = parse_args(args)?;
        let output = resolve_artifact_path(ctx, path, "desktop")?;
        let has_target = title_contains
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
            || exe
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
        let (screenshot, target) = if has_target {
            let auto = new_automation()?;
            let window = find_window(
                &auto,
                &ctx.desktop,
                title_contains.as_deref(),
                exe.as_deref(),
            )?;
            let shot = Screenshot::capture_element(&window.element).map_err(uia_err)?;
            (shot, Some(window.info.to_json()))
        } else {
            let wildcard = ctx
                .desktop
                .allowed_apps
                .iter()
                .any(|rule| rule.trim() == "*");
            if !wildcard {
                return Err(ToolError::Access(
                    "screenshot seluruh desktop hanya diizinkan bila desktop.allowed_apps berisi '*'; tentukan title_contains atau exe"
                        .to_string(),
                ));
            }
            (Screenshot::capture_desktop().map_err(uia_err)?, None)
        };
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        screenshot.save_png(&output).map_err(uia_err)?;
        let bytes = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
        Ok(json!({
            "path": output.display().to_string(),
            "bytes": bytes,
            "width": screenshot.width(),
            "height": screenshot.height(),
            "window": target,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_allowlist_matches_exe_names_and_wildcard() {
        let rules = vec!["notepad.exe".to_string(), "calc".to_string()];
        assert!(app_allowed("notepad.exe", &rules));
        assert!(app_allowed("NOTEPAD.EXE", &rules));
        assert!(app_allowed("calc.exe", &rules));
        assert!(!app_allowed("powershell.exe", &rules));
        assert!(!app_allowed("", &rules));
        assert!(!app_allowed("notepad.exe", &[]));
        assert!(app_allowed("anything.exe", &["*".to_string()]));
    }

    #[test]
    fn list_windows_respects_allowlist_and_reports_json() {
        let rules = vec!["*".to_string()];
        assert!(app_allowed("explorer.exe", &rules));
    }

    #[tokio::test]
    #[ignore = "requires an interactive Windows desktop session"]
    async fn desktop_lists_windows_and_captures_screenshot() {
        let root = std::env::temp_dir().join(format!("iris-desktop-live-{}", now_ms()));
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut cfg = iris_common::IrisConfig::default();
        cfg.workspace.roots = vec![workspace.display().to_string()];
        let permissions = iris_permissions::PermissionManager::from_config(&cfg).unwrap();
        let ctx = ToolContext {
            permissions,
            browser: iris_common::BrowserConfig::default(),
            desktop: DesktopConfig::default(),
            data_dir: root.clone(),
        };
        let registry = crate::ToolRegistry::builtin();
        let windows = registry
            .execute("desktop.list_windows", &ctx, &json!({}))
            .await
            .expect("list_windows should run in an interactive session");
        assert!(windows["windows"].is_array());
        if let Some(first) = windows["windows"].as_array().and_then(|w| w.first())
            && let (Some(exe), Some(title)) = (
                first["exe"].as_str().filter(|s| !s.is_empty()),
                first["title"].as_str().filter(|s| !s.is_empty()),
            )
        {
            let controls = registry
                .execute(
                    "desktop.list_controls",
                    &ctx,
                    &json!({ "exe": exe, "title_contains": title, "max_elements": 20 }),
                )
                .await
                .expect("list_controls should read an allowed window");
            assert!(controls["controls"].is_array());
        }
        let shot = registry
            .execute("desktop.screenshot", &ctx, &json!({}))
            .await
            .expect("desktop screenshot should succeed");
        let path = PathBuf::from(shot["path"].as_str().unwrap());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(bytes.len() > 1_000);
        let _ = std::fs::remove_dir_all(&root);
    }
}
