use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use egui::{Painter, Rect, TextureHandle, TextureOptions};

use super::icon_surface::texture_cache_epoch;
use crate::ui::paint_texture_fit;

const PREVIEW_DOCUMENT_PNG: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/theme_preview_document.png"));
const PREVIEW_PHOTO_PNG: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/theme_preview_photo.png"));
const PREVIEW_MUSIC_PNG: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/theme_preview_music.png"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewAsset {
    Document,
    Photo,
    Music,
}

impl PreviewAsset {
    fn index(self) -> usize {
        match self {
            Self::Document => 0,
            Self::Photo => 1,
            Self::Music => 2,
        }
    }

    fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::Document => PREVIEW_DOCUMENT_PNG,
            Self::Photo => PREVIEW_PHOTO_PNG,
            Self::Music => PREVIEW_MUSIC_PNG,
        }
    }

    fn tex_name(self) -> &'static str {
        match self {
            Self::Document => "lp_preview_document",
            Self::Photo => "lp_preview_photo",
            Self::Music => "lp_preview_music",
        }
    }
}

static DECODED_PREVIEWS: [OnceLock<Arc<egui::ColorImage>>; 3] =
    [OnceLock::new(), OnceLock::new(), OnceLock::new()];

fn decoded_image(asset: PreviewAsset) -> &'static Arc<egui::ColorImage> {
    DECODED_PREVIEWS[asset.index()].get_or_init(|| {
        let img = match image::load_from_memory(asset.png_bytes()) {
            Ok(dyn_img) => {
                let rgba = dyn_img.to_rgba8();
                egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                )
            }
            Err(_) => egui::ColorImage::filled([32, 32], egui::Color32::LIGHT_BLUE),
        };
        Arc::new(img)
    })
}

#[derive(Clone, Default)]
struct CachedPreviewTextures {
    epoch: u64,
    handles: [Option<TextureHandle>; 3],
}

pub fn preview_icon_texture(ctx: &egui::Context, asset: PreviewAsset) -> TextureHandle {
    let cur_epoch = texture_cache_epoch().load(Ordering::Acquire);
    let cache_id = egui::Id::NULL;

    if let Some(tex) = ctx.data_mut(|d| {
        let entry = d.get_temp_mut_or_default::<CachedPreviewTextures>(cache_id);
        if entry.epoch != cur_epoch {
            entry.epoch = cur_epoch;
            entry.handles = [None, None, None];
        }
        entry.handles[asset.index()].clone()
    }) {
        return tex;
    }

    let handle = ctx.load_texture(
        asset.tex_name(),
        Arc::clone(decoded_image(asset)),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| {
        let entry = d.get_temp_mut_or_default::<CachedPreviewTextures>(cache_id);
        entry.epoch = cur_epoch;
        entry.handles[asset.index()] = Some(handle.clone());
    });
    handle
}

pub fn paint_preview_icon(
    ctx: &egui::Context,
    painter: &Painter,
    asset: PreviewAsset,
    bounds: Rect,
    opacity: f32,
) {
    let tex = preview_icon_texture(ctx, asset);
    paint_texture_fit(painter, &tex, bounds, opacity);
}
