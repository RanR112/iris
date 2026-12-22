#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{Context, Result};
use eframe::egui;
use iris_core::IrisCore;
use iris_ui::IrisApp;
use iris_ui::brand;

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn show_error_dialog(message: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::PCWSTR;

        let title: Vec<u16> = std::ffi::OsStr::new(brand::APP_NAME)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let body: Vec<u16> = std::ffi::OsStr::new(message)
            .encode_wide()
            .chain(Some(0))
            .collect();
        unsafe {
            let _ = MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{message}");
    }
}

fn run() -> Result<()> {
    init_tracing();
    let core = IrisCore::init().context("menginisialisasi Iris Core")?;
    let data_dir = core.data_dir().display().to_string();
    tracing::info!(data_dir = %data_dir, "starting Iris");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(brand::APP_TITLE)
            .with_icon(brand::window_icon())
            .with_position([90.0, 50.0])
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        brand::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(IrisApp::new(core, &cc.egui_ctx)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        tracing::error!("{error:#}");
        show_error_dialog(&format!("Iris gagal dimulai:\n\n{error:#}"));
        std::process::exit(1);
    }
}
