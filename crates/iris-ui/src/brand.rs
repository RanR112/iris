//! Brand assets shared by the desktop window, tray, and in-app UI.

use std::sync::OnceLock;

use egui::{ColorImage, Context, IconData, TextureHandle, TextureOptions};

pub const APP_NAME: &str = "Iris";
pub const APP_TAGLINE: &str = "Universal AI Harness";
pub const APP_TITLE: &str = "Iris — Universal AI Harness";

const LOGO_PNG: &[u8] = include_bytes!("../../../resources/icons/iris-logo.png");
const ICON_PADDING_RATIO: f32 = 0.90;

fn logo_image() -> &'static image::RgbaImage {
    static LOGO: OnceLock<image::RgbaImage> = OnceLock::new();
    LOGO.get_or_init(|| {
        image::load_from_memory(LOGO_PNG)
            .expect("embedded Iris logo must be a valid PNG")
            .to_rgba8()
    })
}

/// Raw RGBA pixels for an OS icon or tray icon. The logo is fitted into a
/// transparent square with a small margin so it stays readable at 16-32 px.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let inner = ((size as f32) * ICON_PADDING_RATIO).round().max(1.0) as u32;
    let source = logo_image();
    let resized =
        image::imageops::resize(source, inner, inner, image::imageops::FilterType::Lanczos3);
    let mut canvas = vec![0u8; (size as usize) * (size as usize) * 4];
    let offset = (size - inner) / 2;
    for y in 0..inner {
        for x in 0..inner {
            let src_idx = ((y * inner + x) * 4) as usize;
            let dst_idx = (((y + offset) * size + (x + offset)) * 4) as usize;
            canvas[dst_idx..dst_idx + 4].copy_from_slice(&resized.as_raw()[src_idx..src_idx + 4]);
        }
    }
    canvas
}

/// Window/taskbar icon passed to eframe's `ViewportBuilder::with_icon`.
pub fn window_icon() -> IconData {
    let size = 256;
    IconData {
        rgba: icon_rgba(size),
        width: size,
        height: size,
    }
}

/// Embedded logo texture for the in-app sidebar and welcome screen.
pub fn load_logo_texture(ctx: &Context) -> TextureHandle {
    const TEXTURE_SIZE: u32 = 256;
    let resized = image::imageops::resize(
        logo_image(),
        TEXTURE_SIZE,
        TEXTURE_SIZE,
        image::imageops::FilterType::Lanczos3,
    );
    let color_image = ColorImage::from_rgba_unmultiplied(
        [TEXTURE_SIZE as usize, TEXTURE_SIZE as usize],
        resized.as_raw(),
    );
    ctx.load_texture("iris-logo", color_image, TextureOptions::LINEAR)
}
