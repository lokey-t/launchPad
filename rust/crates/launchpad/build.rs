use std::path::{Path, PathBuf};

use image::imageops::FilterType;

fn main() {
    println!("cargo:rerun-if-changed=res/launchpad.rc");
    println!("cargo:rerun-if-changed=res/launchpad.manifest");
    println!("cargo:rerun-if-changed=../../../Assets/app.ico");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR missing"));
    for slug in ["document", "photo", "music"] {
        let src = format!("../../../Assets/ThemePreview/{slug}.png");
        println!("cargo:rerun-if-changed={src}");
        let dst = out_dir.join(format!("theme_preview_{slug}.png"));
        prescale_preview_png(Path::new(&src), &dst, 192);
    }

    embed_resource::compile("res/launchpad.rc", embed_resource::NONE)
        .manifest_required()
        .expect("failed to compile Windows resources");
}

fn prescale_preview_png(src: &Path, dst: &Path, target_w: u32) {
    let img = image::open(src)
        .unwrap_or_else(|e| panic!("failed to decode preview icon '{}': {e}", src.display()));
    let (w, h) = (img.width().max(1), img.height().max(1));
    let out_img = if w > target_w {
        let target_h = ((u64::from(h) * u64::from(target_w)) / u64::from(w)).max(1) as u32;
        img.resize_exact(target_w, target_h, FilterType::Triangle)
    } else {
        img
    };
    out_img
        .save(dst)
        .unwrap_or_else(|e| panic!("failed to write prescaled icon '{}': {e}", dst.display()));
}
