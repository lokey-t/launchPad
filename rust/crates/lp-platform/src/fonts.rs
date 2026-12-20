use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use memmap2::Mmap;

#[derive(Debug, Clone, Copy, Default)]
pub struct FontLoadReport {
    pub latin_loaded: bool,
    pub cjk_loaded: bool,
}

struct MappedSystemFonts {
    latin: Option<&'static [u8]>,
    cjk: Option<&'static [u8]>,
    symbol: Option<&'static [u8]>,
}

static MAPPED_FONTS: OnceLock<MappedSystemFonts> = OnceLock::new();

fn mmap_leaked(path: &std::path::Path) -> Option<&'static [u8]> {
    let file = File::open(path).ok()?;
    // SAFETY: System font files under `%WINDIR%\Fonts` are read-only immutable OS font assets;
    // the mapping is leaked for `'static` lifetime so `egui` reads directly without copying into heap.
    let mmap = unsafe { Mmap::map(&file).ok()? };
    let leaked: &'static Mmap = Box::leak(Box::new(mmap));
    Some(leaked.as_ref())
}

fn mapped_fonts() -> &'static MappedSystemFonts {
    MAPPED_FONTS.get_or_init(|| {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let fonts_dir = PathBuf::from(windir).join("Fonts");

        let latin = mmap_leaked(&fonts_dir.join("segoeui.ttf"));
        let cjk = mmap_leaked(&fonts_dir.join("msyh.ttc"))
            .or_else(|| mmap_leaked(&fonts_dir.join("simsun.ttc")));
        let symbol = mmap_leaked(&fonts_dir.join("seguisym.ttf"));

        MappedSystemFonts { latin, cjk, symbol }
    })
}

/// Maps Windows system fonts via `memmap2` without embedding font bytes into the executable
/// and registers Segoe UI (Latin) before Microsoft YaHei / SimSun (CJK) and Segoe UI Symbol.
pub fn install_system_fonts(ctx: &egui::Context) -> FontLoadReport {
    let fonts = mapped_fonts();
    let mut defs = egui::FontDefinitions::empty();
    let mut order = Vec::with_capacity(3);

    if let Some(slice) = fonts.latin {
        defs.font_data.insert(
            "segoeui".to_owned(),
            Arc::new(egui::FontData::from_static(slice)),
        );
        order.push("segoeui".to_owned());
    }

    if let Some(slice) = fonts.cjk {
        defs.font_data.insert(
            "msyh".to_owned(),
            Arc::new(egui::FontData::from_static(slice)),
        );
        order.push("msyh".to_owned());
    }

    if let Some(slice) = fonts.symbol {
        defs.font_data.insert(
            "seguisym".to_owned(),
            Arc::new(egui::FontData::from_static(slice)),
        );
        order.push("seguisym".to_owned());
    }

    if !order.is_empty() {
        defs.families
            .insert(egui::FontFamily::Proportional, order.clone());
        defs.families.insert(egui::FontFamily::Monospace, order);
        ctx.set_fonts(defs);
    }

    FontLoadReport {
        latin_loaded: fonts.latin.is_some(),
        cjk_loaded: fonts.cjk.is_some(),
    }
}
