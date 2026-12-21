use anyhow::{Context, Result};
use eframe::egui;
use iris_core::IrisCore;
use iris_ui::IrisApp;

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn main() -> Result<()> {
    init_tracing();
    let core = IrisCore::init().context("menginisialisasi Iris Core")?;
    let data_dir = core.data_dir().display().to_string();
    tracing::info!(data_dir = %data_dir, "starting Iris Desktop");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Iris — Universal AI Harness")
            .with_position([90.0, 50.0])
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Iris",
        options,
        Box::new(move |cc| Ok(Box::new(IrisApp::new(core, &cc.egui_ctx)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))?;
    Ok(())
}
