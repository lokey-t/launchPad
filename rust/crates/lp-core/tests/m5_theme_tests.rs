use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use lp_core::config::{AppCategory, IconEffectOptions, LauncherConfig, ThemeProfile, new_id};
use lp_core::theme::{
    SHADOW_CANVAS_MAX_DIST, change_palette, clamp_sun_offset, format_rgb_hex, glass_depth,
    glass_strength, glass_surface_color, hsv_to_rgb, plugin_dependency, presets, resolve,
    rgb_to_hsv, select_icon_border_mode, shadow_drop_offset, shadow_from_sun_offset,
    sun_offset_from_shadow, try_parse_rgb_hex, visible_icon_border_mode,
};
use lp_core::theme_preset::{
    asset_entry_name, delete_preset, export_preset, import_preset, inspect_archive,
    is_newer_preset_version, list_presets, load_preset, save_preset, theme_assets_dir,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("launchpad_{prefix}_{}", new_id()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn qdtstylebackup_rust_roundtrip_and_unknown_fields_preserved() {
    let src_env = TempDirGuard::new("m5_preset_src");
    let dst_env = TempDirGuard::new("m5_preset_dst");

    let bg_file = src_env.0.join("sample_bg.png");
    let overlay_file = src_env.0.join("future_overlay.png");
    let bg_bytes = b"\x89PNG\r\n\x1a\nrust-bg-payload-bytes";
    let overlay_bytes = b"\x89PNG\r\n\x1a\nfuture-overlay-payload";
    fs::write(&bg_file, bg_bytes).expect("write bg");
    fs::write(&overlay_file, overlay_bytes).expect("write overlay");

    let mut profile = ThemeProfile {
        base_theme: "Dark".to_string(),
        name: "星夜流光".to_string(),
        surface: "#171B22".to_string(),
        text: "#F3F5F8".to_string(),
        accent: "#5C9CE6".to_string(),
        material: "Solid".to_string(),
        glass_blur_strength: 0.72,
        glass_opacity: -1.0,
        glass_color_depth: 0.65,
        background_path: Some(bg_file.to_string_lossy().to_string()),
        background_dim: 0.42,
        icon_background: "#202632".to_string(),
        icon_opacity: 0.55,
        icon_border_mode: "plugin:neon.fx:aurora".to_string(),
        icon_fallback_mode: "Shadow".to_string(),
        icon_border_color: "#88CCFF".to_string(),
        icon_border_width: 2.0,
        icon_shadow_direction: 315.0,
        icon_shadow_depth: 4.5,
        icon_shadow_strength: 0.48,
        ..ThemeProfile::default()
    };
    profile.icon_effects.insert(
        "plugin:neon.fx:aurora".to_string(),
        IconEffectOptions {
            strength: 0.85,
            border_scale: 1.35,
            speed: 0.9,
            extra: [("CustomWave".to_string(), json!("sine"))]
                .into_iter()
                .collect(),
        },
    );
    profile
        .extra
        .insert("FutureThemeFlag".to_string(), json!(true));
    profile.extra.insert(
        "FutureNested".to_string(),
        json!({
            "OverlayAssetPath": overlay_file.to_string_lossy().to_string(),
            "BlurPasses": 3
        }),
    );

    let saved = save_preset(&src_env.0, &profile, "  星夜流光  ").expect("save preset");
    assert_eq!(saved.name, "星夜流光");
    let listed = list_presets(&src_env.0);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, saved.id);

    // Export from src_env, then inspect, import, and load in isolated dst_env
    let exported_path = dst_env.0.join("exported.qdtstylebackup");
    export_preset(&src_env.0, &saved, &exported_path).expect("export preset");
    assert!(exported_path.is_file());

    // Verify ZIP entries match C# ThemePresetService (`manifest.json`, `theme.json`, `assets/<SHA256>.png`)
    {
        let zf = File::open(&exported_path).expect("open exported zip");
        let mut zip = ZipArchive::new(zf).expect("read zip");
        assert!(zip.by_name("manifest.json").is_ok());
        assert!(zip.by_name("theme.json").is_ok());
        let expected_bg_entry = asset_entry_name(bg_bytes, "sample_bg.png");
        let expected_ov_entry = asset_entry_name(overlay_bytes, "future_overlay.png");
        assert!(zip.by_name(&expected_bg_entry).is_ok());
        assert!(zip.by_name(&expected_ov_entry).is_ok());
    }

    // `inspect_archive` must NOT extract files into ThemeAssets
    let inspected = inspect_archive(&dst_env.0, &exported_path).expect("inspect");
    assert_eq!(plugin_dependency(&inspected), Some("neon.fx"));
    assert!(!theme_assets_dir(&dst_env.0).exists());

    // `import_preset` + `load_preset` installs assets into `dst_env/ThemeAssets` and restores all fields
    let imported = import_preset(&dst_env.0, &exported_path).expect("import");
    let loaded = load_preset(&dst_env.0, &imported).expect("load");

    assert_eq!(loaded.name, "星夜流光");
    assert_eq!(loaded.base_theme, "Dark");
    assert_eq!(loaded.surface, "#171B22");
    assert_eq!(loaded.icon_border_mode, "plugin:neon.fx:aurora");
    assert_eq!(loaded.icon_fallback_mode, "Shadow");
    assert!((loaded.background_dim - 0.42).abs() < 1e-6);

    let installed_bg = PathBuf::from(loaded.background_path.as_deref().expect("bg path"));
    assert!(installed_bg.starts_with(theme_assets_dir(&dst_env.0)));
    assert_eq!(
        fs::read(&installed_bg).expect("read installed bg"),
        bg_bytes
    );

    // Unknown top-level, nested asset `*Path`, and effect `extra` fields all survive intact!
    assert_eq!(loaded.extra.get("FutureThemeFlag"), Some(&json!(true)));
    let nested_ov = loaded
        .extra
        .get("FutureNested")
        .and_then(|v| v.get("OverlayAssetPath"))
        .and_then(Value::as_str)
        .expect("nested OverlayAssetPath");
    assert!(PathBuf::from(nested_ov).starts_with(theme_assets_dir(&dst_env.0)));
    assert_eq!(
        fs::read(nested_ov).expect("read nested asset"),
        overlay_bytes
    );
    assert_eq!(
        loaded.icon_effects["plugin:neon.fx:aurora"]
            .extra
            .get("CustomWave"),
        Some(&json!("sine"))
    );

    delete_preset(&dst_env.0, &imported).expect("delete preset");
    assert!(list_presets(&dst_env.0).is_empty());
}

#[test]
fn qdtstylebackup_handcrafted_csharp_archive_and_security_guards() {
    let env = TempDirGuard::new("m5_csharp_compat");
    let archive_path = env.0.join("csharp_made.qdtstylebackup");

    let raw_asset = b"GIF89a-mock-csharp-asset-stream";
    let mut sha_hex = String::with_capacity(64);
    for b in Sha256::digest(raw_asset) {
        use std::fmt::Write as _;
        let _ = write!(&mut sha_hex, "{b:02X}");
    }
    let asset_key = format!("assets/{sha_hex}.gif");

    // Hand-craft a C# `ThemePresetService.Write` archive (including UTF-8 BOM, legacy Liquid, newer version 9.1.0.0)
    {
        let f = File::create(&archive_path).expect("create csharp zip");
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all("\u{FEFF}".as_bytes()).unwrap();
        zip.write_all(br#"{"Format":"LaunchPad.Theme","FormatVersion":1,"Version":"9.1.0.0"}"#)
            .unwrap();

        let csharp_theme_json = format!(
            "\u{FEFF}{}",
            json!({
                "BaseTheme": "Light",
                "Name": "WPF 雾蓝典藏",
                "Surface": "#EAF2F6",
                "Text": "#1F2933",
                "Accent": "#296992",
                "Material": "Liquid",
                "GlassOpacity": 0.64,
                "GlassColorDepth": 0.58,
                "BackgroundPath": format!("qdtasset:{asset_key}"),
                "BackgroundDim": 0.28,
                "IconBackground": "#FFFFFF",
                "IconOpacity": 0.35,
                "IconBorderMode": "plugin:wpf.legacy:prism",
                "IconFallbackMode": "Line",
                "IconBorderColor": "#4488CC",
                "IconBorderWidth": 1.5,
                "CSharpCustomMetadata": {
                    "Author": "CSharpUser",
                    "Tags": ["frosted", "retro"]
                },
                "ExperimentalScalar": 123
            })
        );
        zip.start_file("theme.json", opts).unwrap();
        zip.write_all(csharp_theme_json.as_bytes()).unwrap();

        zip.start_file(&asset_key, opts).unwrap();
        zip.write_all(raw_asset).unwrap();
        zip.finish().unwrap();
    }

    let imported = import_preset(&env.0, &archive_path).expect("import csharp archive");
    assert_eq!(imported.name, "WPF 雾蓝典藏");
    assert_eq!(imported.version, "9.1.0.0");
    assert!(is_newer_preset_version(Some(&imported.version)));

    let loaded = load_preset(&env.0, &imported).expect("load csharp archive");
    // Legacy `Liquid` migrated to `Frosted`, legacy `GlassOpacity` honored by `glass_strength`
    assert_eq!(loaded.material, "Frosted");
    assert!((glass_strength(&loaded) - 0.64).abs() < 1e-6);
    assert!((glass_depth(&loaded) - 0.58).abs() < 1e-6);
    assert_eq!(loaded.source_version.as_deref(), Some("9.1.0.0"));
    assert_eq!(plugin_dependency(&loaded), Some("wpf.legacy"));
    assert_eq!(visible_icon_border_mode(&loaded, |_| false), "Line");
    assert_eq!(
        visible_icon_border_mode(&loaded, |m| m == "plugin:wpf.legacy:prism"),
        "plugin:wpf.legacy:prism"
    );
    assert_eq!(loaded.extra.get("ExperimentalScalar"), Some(&json!(123)));
    assert_eq!(
        loaded
            .extra
            .get("CSharpCustomMetadata")
            .and_then(|v| v.get("Author")),
        Some(&json!("CSharpUser"))
    );

    let extracted = PathBuf::from(loaded.background_path.as_deref().unwrap());
    assert_eq!(fs::read(&extracted).unwrap(), raw_asset);

    // Security check: external path reference inside `theme.json` without `qdtasset:` must be rejected
    let evil_path = env.0.join("external_ref.qdtstylebackup");
    {
        let f = File::create(&evil_path).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(br#"{"Format":"LaunchPad.Theme","FormatVersion":1,"Version":"2.0.0"}"#)
            .unwrap();
        zip.start_file("theme.json", opts).unwrap();
        zip.write_all(br#"{"Name":"Evil","BackgroundPath":"C:\\Windows\\win.ini"}"#)
            .unwrap();
        zip.finish().unwrap();
    }
    assert!(import_preset(&env.0, &evil_path).is_err());
}

#[test]
fn theme_resolve_all_category_override_combinations_and_presets() {
    assert_eq!(presets().len(), 6);

    let mut cfg = LauncherConfig::default();
    let global = ThemeProfile {
        base_theme: "Light".to_string(),
        name: "GlobalBase".to_string(),
        surface: "#F5F7FA".to_string(),
        text: "#111213".to_string(),
        accent: "#2266AA".to_string(),
        material: "Solid".to_string(),
        glass_blur_strength: 0.70,
        glass_color_depth: 0.70,
        background_path: Some(r"C:\Global\bg.png".to_string()),
        background_dim: 0.25,
        icon_background: "#EEEEEE".to_string(),
        icon_opacity: 0.20,
        icon_border_mode: "Shadow".to_string(),
        icon_border_color: "#CCCCCC".to_string(),
        icon_border_width: 1.0,
        ..ThemeProfile::default()
    };
    cfg.global_theme = Some(global.clone());

    let cat_custom = ThemeProfile {
        base_theme: "Dark".to_string(),
        name: "CatCustom".to_string(),
        surface: "#181A20".to_string(),
        text: "#FAFAFC".to_string(),
        accent: "#EE6688".to_string(),
        material: "Frosted".to_string(),
        glass_blur_strength: 0.45,
        glass_color_depth: 0.50,
        background_path: Some(r"C:\Cat\video.mp4".to_string()),
        background_dim: 0.60,
        icon_background: "#223344".to_string(),
        icon_opacity: 0.80,
        icon_border_mode: "Line".to_string(),
        icon_border_color: "#FF88AA".to_string(),
        icon_border_width: 3.0,
        ..ThemeProfile::default()
    };

    // Exhaustively verify all 16 combinations of (OverrideColors, OverrideBackground, OverrideMaterial, OverrideIcons)
    for mask in 0..16u8 {
        let ov_colors = (mask & 1) != 0;
        let ov_bg = (mask & 2) != 0;
        let ov_mat = (mask & 4) != 0;
        let ov_icons = (mask & 8) != 0;

        let mut ov = cat_custom.clone();
        ov.override_colors = ov_colors;
        ov.override_background = ov_bg;
        ov.override_material = Some(ov_mat);
        ov.override_icons = ov_icons;

        let mut cat = AppCategory::new("TestCat");
        cat.theme_override = Some(ov);

        let res = resolve(&cfg, Some(&cat), false);
        assert_eq!(
            res.surface.as_str(),
            if ov_colors {
                cat_custom.surface.as_str()
            } else {
                global.surface.as_str()
            }
        );
        assert_eq!(
            res.accent.as_str(),
            if ov_colors {
                cat_custom.accent.as_str()
            } else {
                global.accent.as_str()
            }
        );
        assert_eq!(
            res.background_path,
            if ov_bg {
                cat_custom.background_path.clone()
            } else {
                global.background_path.clone()
            }
        );
        assert!(
            (res.background_dim
                - if ov_bg {
                    cat_custom.background_dim
                } else {
                    global.background_dim
                })
            .abs()
                < 1e-6
        );
        assert_eq!(
            res.material.as_str(),
            if ov_mat {
                cat_custom.material.as_str()
            } else {
                global.material.as_str()
            }
        );
        assert_eq!(
            res.icon_border_mode.as_str(),
            if ov_icons {
                cat_custom.icon_border_mode.as_str()
            } else {
                global.icon_border_mode.as_str()
            }
        );
    }

    // Legacy `override_material: None` inherits `override_colors` (matching C# `ov.OverrideMaterial ?? ov.OverrideColors`)
    let mut legacy_ov = cat_custom.clone();
    legacy_ov.override_colors = true;
    legacy_ov.override_material = None;
    let mut legacy_cat = AppCategory::new("Legacy");
    legacy_cat.theme_override = Some(legacy_ov);
    assert_eq!(resolve(&cfg, Some(&legacy_cat), false).material, "Frosted");

    // `change_palette` swaps palette colors only while keeping material, background, and icon settings
    let mut frosted = cat_custom.clone();
    frosted.extra.insert("KeepMe".to_string(), json!(99));
    let swapped = change_palette(&frosted, &presets()[0]);
    assert_eq!(swapped.name, "云白");
    assert_eq!(swapped.material, "Frosted");
    assert_eq!(swapped.background_path, cat_custom.background_path);
    assert_eq!(swapped.icon_border_mode, "Line");
    assert_eq!(swapped.extra.get("KeepMe"), Some(&json!(99)));

    // `glass_surface_color` scales alpha with `glass_color_depth` in Frosted mode and is 255 in Solid mode
    let frosted_rgba = glass_surface_color(&cat_custom);
    assert_eq!(frosted_rgba[3], 128);
    assert_eq!(glass_surface_color(&global)[3], 255);

    // `select_icon_border_mode` records built-in fallback before switching to plugin style
    let mut p = global;
    select_icon_border_mode(&mut p, "Line");
    select_icon_border_mode(&mut p, "plugin:fx:spark");
    assert_eq!(p.icon_fallback_mode, "Line");
    assert_eq!(p.icon_border_mode, "plugin:fx:spark");
}

#[test]
fn shadow_sun_angle_distance_and_hsv_hex_pure_functions() {
    // 270° (default WPF shadow pointing straight down): sun must sit straight UP (`dx ≈ 0, dy < 0`)
    // and drop shadow offset must point straight DOWN (`ox ≈ 0, oy > 0`)!
    let (sun_x, sun_y) = sun_offset_from_shadow(270.0, 5.0, SHADOW_CANVAS_MAX_DIST);
    assert!(sun_x.abs() < 1e-6);
    assert!((sun_y - (-43.0)).abs() < 1e-6);
    let (drop_x, drop_y) = shadow_drop_offset(270.0, 5.0);
    assert!(drop_x.abs() < 1e-4);
    assert!((drop_y - 5.0).abs() < 1e-4);

    // Round-trip across angles and depths
    for &deg in &[
        0.0, 30.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0, 359.0,
    ] {
        for &depth in &[0.5, 3.0, 7.2, 10.0] {
            let (dx, dy) = sun_offset_from_shadow(deg, depth, SHADOW_CANVAS_MAX_DIST);
            let (rt_deg, rt_depth) = shadow_from_sun_offset(dx, dy, SHADOW_CANVAS_MAX_DIST);
            let diff_deg = (rt_deg - deg).rem_euclid(360.0);
            let shortest_ang = diff_deg.min(360.0 - diff_deg);
            assert!(
                shortest_ang < 1e-4,
                "angle mismatch: expected {deg}, got {rt_deg}"
            );
            assert!(
                (rt_depth - depth).abs() < 1e-4,
                "depth mismatch: expected {depth}, got {rt_depth}"
            );
        }
    }

    // Center zero offset returns `(270.0, 0.0)` without NaN; outer drag clamps cleanly to orbit radius `86.0`
    assert_eq!(
        shadow_from_sun_offset(0.0, 0.0, SHADOW_CANVAS_MAX_DIST),
        (270.0, 0.0)
    );
    let (cx, cy) = clamp_sun_offset(300.0, -400.0, SHADOW_CANVAS_MAX_DIST);
    let clamped_r = (cx * cx + cy * cy).sqrt();
    assert!((clamped_r - SHADOW_CANVAS_MAX_DIST).abs() < 1e-6);
    let (_, max_depth) = shadow_from_sun_offset(cx, cy, SHADOW_CANVAS_MAX_DIST);
    assert!((max_depth - 10.0).abs() < 1e-6);

    // HSV <-> RGB & Hex round-trip for all 6 preset colors and shorthand hex
    assert_eq!(try_parse_rgb_hex("#2aF"), Some([0x22, 0xAA, 0xFF]));
    assert_eq!(try_parse_rgb_hex("1E293B"), Some([0x1E, 0x29, 0x3B]));
    assert_eq!(try_parse_rgb_hex("#ZZZZZZ"), None);
    for preset in presets() {
        for hex in [&preset.surface, &preset.text, &preset.accent] {
            let rgb = try_parse_rgb_hex(hex).expect("valid preset hex");
            let (h, s, v) = rgb_to_hsv(rgb);
            let back = hsv_to_rgb(h, s, v);
            for c in 0..3 {
                assert!(
                    (i16::from(rgb[c]) - i16::from(back[c])).abs() <= 1,
                    "HSV roundtrip drift on {hex}: {rgb:?} -> {back:?}"
                );
            }
            assert_eq!(format_rgb_hex(rgb), hex.to_ascii_uppercase());
        }
    }
}
