use lp_core::config::ThemeProfile;
use lp_core::effects::{
    DotNetRandom, EffectPalette, EffectParams, build_draw_ops, parse_effect, rasterize_ops,
    render_effect, validate_effect,
};
use lp_core::plugin_manifest::{
    ManifestKind, PluginManifest, inspect_manifest_text, is_valid_relative_path, parse_version,
    validate_manifest,
};
use lp_core::svg::{parse_svg, rasterize_svg};
use serde_json::{Value, json};

fn base_manifest() -> Value {
    json!({
        "id": "sample.calculator",
        "name": "Calculator",
        "version": "1.0.0",
        "apiVersion": 2,
        "author": "LaunchPad",
        "description": "Arithmetic",
        "runtime": "native",
        "executable": "Calculator.exe",
        "lifetime": "session",
        "icon": "icon.svg",
        "searchPrefix": "=",
        "permissions": ["clipboard.write"],
        "commands": [{"id": "copy", "title": "Copy", "context": false}],
        "settings": [{"key": "digits", "title": "Digits", "default": "4"}],
        "iconStyles": [],
        "pages": []
    })
}

fn parse_manifest(value: &Value) -> Result<PluginManifest, String> {
    let text = serde_json::to_string(value).unwrap();
    match inspect_manifest_text(&text).map_err(|e| e.to_string())? {
        ManifestKind::V2(m) => {
            validate_manifest(&m).map_err(|e| e.to_string())?;
            Ok(*m)
        }
        ManifestKind::LegacyV1(_) => Err("unexpected legacy".to_string()),
    }
}

fn assert_rejected(value: &Value, label: &str) {
    assert!(
        parse_manifest(value).is_err(),
        "expected rejection: {label}"
    );
}

#[test]
fn v2_manifest_valid_and_each_rule_rejected() {
    let valid = parse_manifest(&base_manifest()).unwrap();
    assert_eq!(valid.lifetime(), "session");
    assert!(valid.has_permission("clipboard.write"));

    let mut m = base_manifest();
    m["id"] = json!("Bad.Id");
    assert_rejected(&m, "uppercase id");
    let mut m = base_manifest();
    m["id"] = json!("ab");
    assert_rejected(&m, "short id");
    let mut m = base_manifest();
    m["id"] = json!("a..b");
    assert_rejected(&m, "dotdot id");
    let mut m = base_manifest();
    m["apiVersion"] = json!(3);
    assert_rejected(&m, "api version");
    let mut m = base_manifest();
    m["version"] = json!("1.x");
    assert_rejected(&m, "version");
    let mut m = base_manifest();
    m["name"] = json!("   ");
    assert_rejected(&m, "empty name");
    let mut m = base_manifest();
    m["name"] = json!("x".repeat(101));
    assert_rejected(&m, "long name");
    let mut m = base_manifest();
    m["description"] = json!("x".repeat(2001));
    assert_rejected(&m, "long description");
    let mut m = base_manifest();
    m["author"] = json!("x".repeat(101));
    assert_rejected(&m, "long author");
    let mut m = base_manifest();
    m["runtime"] = json!("sharedDotNet");
    assert_rejected(&m, "removed runtime");
    let mut m = base_manifest();
    m["lifetime"] = json!("forever");
    assert_rejected(&m, "bad lifetime");
    let mut m = base_manifest();
    m["executable"] = json!("Calculator.dll");
    assert_rejected(&m, "dll executable");
    let mut m = base_manifest();
    m["executable"] = json!("../Calculator.exe");
    assert_rejected(&m, "traversal executable");
    let mut m = base_manifest();
    m["executable"] = Value::Null;
    assert_rejected(&m, "missing executable");
    let mut m = base_manifest();
    m["icon"] = json!("icon.bmp");
    assert_rejected(&m, "icon extension");
    let mut m = base_manifest();
    m["searchPrefix"] = json!("");
    assert_rejected(&m, "empty prefix");
    let mut m = base_manifest();
    m["searchPrefix"] = json!("x".repeat(31));
    assert_rejected(&m, "long prefix");
    let mut m = base_manifest();
    m["permissions"] = json!(["network.all"]);
    assert_rejected(&m, "unknown permission");
    let mut m = base_manifest();
    m["permissions"] = json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert_rejected(&m, "too many permissions");
    let mut m = base_manifest();
    m["commands"] = json!(vec![json!({"id": "copy", "title": "Copy"}); 31]);
    assert_rejected(&m, "too many commands");
    let mut m = base_manifest();
    m["commands"] = json!([{"id": "copy", "title": "Copy"}, {"id": "copy", "title": "Dup"}]);
    assert_rejected(&m, "duplicate command");
    let mut m = base_manifest();
    m["commands"] = json!([{"id": "bad id", "title": "Copy"}]);
    assert_rejected(&m, "bad command id");
    let mut m = base_manifest();
    m["commands"] = json!([{"id": "copy", "title": "  "}]);
    assert_rejected(&m, "empty command title");
    let mut m = base_manifest();
    m["settings"] = json!(vec![json!({"key": "k", "title": "T"}); 21]);
    assert_rejected(&m, "too many settings");
    let mut m = base_manifest();
    m["settings"] = json!([{"key": "a", "title": "A"}, {"key": "a", "title": "B"}]);
    assert_rejected(&m, "duplicate setting");
    let mut m = base_manifest();
    m["settings"] = json!([{"key": "bad key", "title": "T"}]);
    assert_rejected(&m, "bad setting key");
    let mut m = base_manifest();
    m["settings"] = json!([{"key": "k", "title": "T", "default": "x".repeat(4097)}]);
    assert_rejected(&m, "long default");
    let mut m = base_manifest();
    m["pages"] = json!([{"id": "home", "name": "Home", "entry": "index.html"}]);
    assert_rejected(&m, "pages on native");

    // icon styles
    let mut m = base_manifest();
    m["iconStyles"] = json!([{"id": "glow", "name": "Glow", "renderer": "declarative", "effect": {"version": 1, "layers": [{"kind": "Fill", "color": "$accent"}]}}]);
    assert!(parse_manifest(&m).is_ok());
    let mut m = base_manifest();
    m["iconStyles"] = json!([{"id": "glow", "name": "Glow", "renderer": "declarative"}]);
    assert_rejected(&m, "declarative missing effect");
    let mut m = base_manifest();
    m["iconStyles"] = json!([{"id": "glow", "name": "Glow", "renderer": "neumorphic", "effect": {"version": 1, "layers": [{"kind": "Fill"}]}}]);
    assert_rejected(&m, "neumorphic with effect");
    let mut m = base_manifest();
    m["iconStyles"] = json!([{"id": "glow", "name": "Glow", "renderer": "shader"}]);
    assert_rejected(&m, "unknown renderer");
    let mut m = base_manifest();
    m["iconStyles"] = json!([{"id": "Bad", "name": "Glow", "renderer": "neumorphic"}]);
    assert_rejected(&m, "bad style id");
    let mut m = base_manifest();
    m["iconStyles"] = json!(vec![
        json!({"id": "a1", "name": "n", "renderer": "neumorphic"});
        9
    ]);
    assert_rejected(&m, "too many styles");

    // Appearance restrictions
    let appearance = |extra: Value| {
        let mut m = json!({
            "id": "sample.appearance",
            "name": "Appearance",
            "version": "1.0.0",
            "apiVersion": 2,
            "runtime": "appearance",
            "iconStyles": [{"id": "neumo", "name": "Neumo", "renderer": "neumorphic"}]
        });
        if let Value::Object(extra_map) = extra {
            for (k, v) in extra_map {
                m[k] = v;
            }
        }
        m
    };
    assert!(parse_manifest(&appearance(json!({}))).is_ok());
    assert_rejected(
        &appearance(json!({"executable": "a.exe"})),
        "appearance executable",
    );
    assert_rejected(
        &appearance(json!({"commands": [{"id": "c", "title": "C"}]})),
        "appearance commands",
    );
    assert_rejected(
        &appearance(json!({"permissions": ["clipboard.write"]})),
        "appearance permissions",
    );
    assert_rejected(&appearance(json!({"hasWindow": true})), "appearance window");
    assert_rejected(
        &appearance(json!({"supportsHotkey": true})),
        "appearance hotkey",
    );
    assert_rejected(
        &appearance(json!({"searchPrefix": "a"})),
        "appearance prefix",
    );
    assert_rejected(
        &appearance(json!({"lifetime": "session"})),
        "appearance lifetime",
    );
    let mut m = appearance(json!({"iconStyles": []}));
    m["iconStyles"] = json!([]);
    assert_rejected(&m, "appearance empty styles");

    // WebPage restrictions
    let webpage = |extra: Value| {
        let mut m = json!({
            "id": "sample.notes",
            "name": "Notes",
            "version": "1.0.0",
            "apiVersion": 2,
            "runtime": "webPage",
            "pages": [{"id": "notes", "name": "Notes", "entry": "index.html"}]
        });
        if let Value::Object(extra_map) = extra {
            for (k, v) in extra_map {
                m[k] = v;
            }
        }
        m
    };
    let valid_web =
        parse_manifest(&webpage(json!({"permissions": ["category.files.read"]}))).unwrap();
    assert_eq!(valid_web.pages.len(), 1);
    assert_rejected(
        &webpage(json!({"executable": "a.exe"})),
        "webPage executable",
    );
    assert_rejected(&webpage(json!({"pages": []})), "webPage empty pages");
    assert_rejected(
        &webpage(json!({"permissions": ["clipboard.write"]})),
        "webPage permission",
    );
    assert_rejected(
        &webpage(json!({"commands": [{"id": "c", "title": "C"}]})),
        "webPage commands",
    );
    assert_rejected(&webpage(json!({"hasWindow": true})), "webPage window");
    assert_rejected(
        &webpage(json!({"pages": [{"id": "notes", "name": "Notes", "entry": "index.txt"}]})),
        "page entry extension",
    );
    assert_rejected(
        &webpage(json!({"pages": [{"id": "notes", "name": "Notes", "entry": "../index.html"}]})),
        "page traversal",
    );
    assert_rejected(
        &webpage(
            json!({"pages": [{"id": "a", "name": "A", "entry": "a.html"}, {"id": "a", "name": "B", "entry": "b.html"}]}),
        ),
        "duplicate page id",
    );
    let many_pages: Vec<Value> = (0..9)
        .map(|i| json!({"id": format!("p{i}"), "name": "P", "entry": "index.html"}))
        .collect();
    assert_rejected(&webpage(json!({"pages": many_pages})), "too many pages");

    // Path helpers
    assert!(is_valid_relative_path("assets/icon.svg"));
    assert!(!is_valid_relative_path("/abs.svg"));
    assert!(!is_valid_relative_path("a\\b.svg"));
    assert!(!is_valid_relative_path("dir/CON"));
    assert!(!is_valid_relative_path("dir./x"));
    assert!(!is_valid_relative_path("dir//x"));
    assert!(!is_valid_relative_path("a/b:"));
    assert!(parse_version("1.2") < parse_version("1.2.0"));
    assert!(parse_version("1.10.0") > parse_version("1.9.9"));
    assert!(parse_version("1.2.3.4.5").is_none());
}

#[test]
fn legacy_v1_detection_and_unknown_fields() {
    let v1 = r#"{
        "Id": "sample.calculator", "Name": "Calculator / 计算器", "Version": "1.0.0", "ApiVersion": 1,
        "Runtime": "SharedDotNet", "DotNetMajor": 8, "Executable": "Calculator.dll", "SearchPrefix": "="
    }"#;
    match inspect_manifest_text(v1).unwrap() {
        ManifestKind::LegacyV1(info) => {
            assert_eq!(info.id, "sample.calculator");
            assert_eq!(info.version, "1.0.0");
            assert_eq!(info.runtime, "sharedDotNet");
        }
        _ => panic!("expected legacy"),
    }
    // PascalCase keys without ApiVersion are also legacy v1.
    match inspect_manifest_text(r#"{"Id":"sample.old","Name":"Old"}"#).unwrap() {
        ManifestKind::LegacyV1(info) => assert_eq!(info.id, "sample.old"),
        _ => panic!("expected legacy"),
    }
    // Unknown fields preserved on v2.
    let mut m = base_manifest();
    m["futureField"] = json!({"nested": [1, 2, 3]});
    let parsed = parse_manifest(&m).unwrap();
    assert_eq!(
        parsed.extra.get("futureField"),
        Some(&json!({"nested": [1, 2, 3]}))
    );
    // Errors
    assert!(inspect_manifest_text("{not json").is_err());
    assert!(inspect_manifest_text(r#"{"id":"sample.x","apiVersion":9}"#).is_err());
    assert!(inspect_manifest_text(&format!("{{{}}}", " ".repeat(70000))).is_err());
}

fn sample_effect() -> Value {
    json!({
        "version": 1,
        "layers": [
            {"kind": "Shadow", "color": "$accent", "blur": 8, "opacity": 0.45},
            {"kind": "Fill", "color": "$surface", "gradient": [{"color": "$surface", "offset": 0}, {"color": "$accent", "offset": 1}]},
            {"kind": "Stroke", "color": "$accent", "width": 1.5},
            {"kind": "Noise", "color": "$text", "opacity": 0.2},
            {"kind": "Stripes", "color": "#FFFFFF", "opacity": 0.1, "spacing": 6}
        ],
        "hover": {"scale": 1.04, "y": -2, "duration": 200},
        "press": {"scale": 0.94, "duration": 100},
        "pulseOpacity": 0.8,
        "pulseDuration": 1600
    })
}

#[test]
fn effects_validation_v2_and_v1_field_names() {
    let v2 = parse_effect(&sample_effect()).unwrap();
    validate_effect(&v2).unwrap();
    let mut v1 = sample_effect();
    // Convert all keys to PascalCase to emulate legacy declarations.
    fn pascal(v: &mut Value) {
        match v {
            Value::Object(map) => {
                let entries: Vec<(String, Value)> = map
                    .iter_mut()
                    .map(|(k, v)| {
                        pascal(v);
                        let mut chars = k.chars();
                        let mut out = String::new();
                        if let Some(c) = chars.next() {
                            out.extend(c.to_uppercase());
                        }
                        out.push_str(chars.as_str());
                        (out, v.clone())
                    })
                    .collect();
                map.clear();
                for (k, v) in entries {
                    map.insert(k, v);
                }
            }
            Value::Array(arr) => arr.iter_mut().for_each(pascal),
            _ => {}
        }
    }
    pascal(&mut v1);
    let legacy = parse_effect(&v1).unwrap();
    assert_eq!(v2, legacy);

    // Validation failure cases.
    let check = |mutate: &dyn Fn(&mut Value), label: &str| {
        let mut effect = sample_effect();
        mutate(&mut effect);
        let parsed = parse_effect(&effect);
        let invalid = match parsed {
            Err(_) => true,
            Ok(def) => validate_effect(&def).is_err(),
        };
        assert!(invalid, "expected invalid effect: {label}");
    };
    check(&|e| e["version"] = json!(2), "version");
    check(&|e| e["layers"] = json!([]), "empty layers");
    check(
        &|e| {
            let layers = vec![json!({"kind": "Fill"}); 13];
            e["layers"] = json!(layers);
        },
        "too many layers",
    );
    check(&|e| e["layers"][0]["kind"] = json!("Glow"), "unknown kind");
    check(
        &|e| e["layers"][0]["shape"] = json!("Star"),
        "unknown shape",
    );
    check(&|e| e["layers"][0]["color"] = json!("red"), "bad color");
    check(&|e| e["layers"][0]["color"] = json!("#12345"), "short hex");
    check(&|e| e["layers"][0]["opacity"] = json!(1.5), "opacity range");
    check(&|e| e["layers"][0]["blur"] = json!(17), "blur range");
    check(&|e| e["layers"][0]["width"] = json!(9), "width range");
    check(&|e| e["layers"][0]["x"] = json!(17), "x range");
    check(&|e| e["layers"][0]["radius"] = json!(0.6), "radius range");
    check(&|e| e["layers"][4]["spacing"] = json!(2), "spacing range");
    check(&|e| e["layers"][0]["angle"] = json!(361), "angle range");
    check(
        &|e| e["layers"][1]["gradient"] = json!([{"color": "#fff000", "offset": 0}]),
        "one stop",
    );
    check(
        &|e| e["layers"][1]["gradient"] = json!(vec![json!({"color": "#FFFFFF", "offset": 0}); 9]),
        "nine stops",
    );
    check(
        &|e| {
            e["layers"][1]["gradient"] =
                json!([{"color": "#FFFFFF", "offset": 0.6}, {"color": "#000000", "offset": 0.4}])
        },
        "unordered stops",
    );
    check(&|e| e["hover"]["duration"] = json!(49), "hover duration");
    check(&|e| e["press"]["scale"] = json!(1.3), "press scale");
    check(&|e| e["hover"]["rotation"] = json!(31), "rotation");
    check(&|e| e["pulseOpacity"] = json!(0.2), "pulse opacity");
    check(&|e| e["pulseDuration"] = json!(400), "pulse duration");
    check(&|e| e["hover"] = Value::Null, "null motion");
    check(&|e| e["layers"][4]["spacing"] = json!("abc"), "non-numeric");
}

#[test]
fn effect_draw_ops_counts_gradients_and_raster_pixels() {
    let effect = parse_effect(&sample_effect()).unwrap();
    let profile = ThemeProfile::default();
    let palette = EffectPalette::from_profile(&profile);
    let ops = build_draw_ops(
        &effect,
        &palette,
        (64.0, 64.0),
        EffectParams::from_options(None),
    )
    .unwrap();
    let shadows = ops
        .iter()
        .filter(|op| matches!(op, lp_core::effects::EffectOp::ShadowSample { .. }))
        .count();
    assert_eq!(shadows, 12);
    let noise_dots: usize = ops
        .iter()
        .filter_map(|op| match op {
            lp_core::effects::EffectOp::Noise { dots, .. } => Some(dots.len()),
            _ => None,
        })
        .sum();
    assert_eq!(noise_dots, 180);
    assert!(
        ops.iter()
            .any(|op| matches!(op, lp_core::effects::EffectOp::Fill { .. }))
    );
    assert!(
        ops.iter()
            .any(|op| matches!(op, lp_core::effects::EffectOp::Stroke { .. }))
    );
    assert!(
        ops.iter()
            .any(|op| matches!(op, lp_core::effects::EffectOp::Stripe { .. }))
    );

    // Fixed-seed noise coordinates are deterministic and stay inside the layer rect.
    let first_noise = ops
        .iter()
        .find_map(|op| match op {
            lp_core::effects::EffectOp::Noise { dots, clip, .. } => {
                Some((dots[0].x, dots[0].y, clip.x, clip.y, clip.w))
            }
            _ => None,
        })
        .unwrap();
    let mut rng = DotNetRandom::new(17);
    let exp_x = first_noise.0 as f64 / first_noise.4 as f64;
    let _ = exp_x;
    let first_x = 64.0 * rng.next_double() as f32;
    assert!((first_noise.0 - first_x).abs() < 1e-3);
    assert!(first_noise.1 >= first_noise.3 && first_noise.1 <= first_noise.3 + first_noise.4);

    // Gradient paint angles map to start/end coordinates.
    let fill = ops
        .iter()
        .find_map(|op| match op {
            lp_core::effects::EffectOp::Fill {
                paint: lp_core::effects::PaintSpec::Gradient { start, end, stops },
                ..
            } => Some((*start, *end, stops.len())),
            _ => None,
        })
        .unwrap();
    assert_eq!(fill.2, 2);
    assert!(fill.0 != fill.1);

    let image = rasterize_ops(&ops, 64.0, 64.0, 1.0).unwrap();
    assert_eq!((image.width, image.height), (64, 64));
    assert_eq!(image.pixels.len(), 64 * 64 * 4);
    assert!(image.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    // Center pixel is opaque due to the fill layer.
    let center = ((32 * 64 + 32) * 4) as usize;
    assert!(image.pixels[center + 3] > 0);

    // Strength 0 still validates and renders empty-ish decoration (only zero alpha).
    let zero = render_effect(
        &effect,
        &palette,
        (32.0, 32.0),
        2.0,
        EffectParams {
            strength: 0.0,
            border_scale: 1.0,
        },
    )
    .unwrap();
    assert_eq!((zero.width, zero.height), (64, 64));
    assert!(zero.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    assert!(
        render_effect(
            &effect,
            &palette,
            (600.0, 10.0),
            1.0,
            EffectParams::from_options(None)
        )
        .is_err()
    );
}

#[test]
fn svg_parser_subset_and_limits() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
        <title>Icon</title><desc>desc</desc>
        <g stroke="#fff"><path d="M3 7H21M16 2L21 7 16 12"/><rect x="2" y="2" width="8" height="6" rx="1"/></g>
        <circle cx="12" cy="12" r="4"/><ellipse cx="12" cy="12" rx="3" ry="2"/>
        <line x1="1" y1="1" x2="8" y2="8"/><polyline points="1,2 3,4 5,6"/><polygon points="1,2 3,4 5,6 7,8"/>
        <path d="M2 2 a4 4 0 0 1 8 0 Q 12 8 2 2 Z" fill-rule="evenodd" fill="currentColor"/>
    </svg>"##;
    let graphic = parse_svg(svg).unwrap();
    assert_eq!(graphic.view_box, [0.0, 0.0, 24.0, 24.0]);
    assert!(graphic.parts.len() >= 8);
    let image = rasterize_svg(&graphic, 44, 44, [255, 255, 255, 255]);
    assert_eq!((image.width, image.height), (44, 44));
    assert!(image.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));

    let reject = |bad: &str, label: &str| {
        assert!(parse_svg(bad).is_err(), "expected SVG rejection: {label}");
    };
    reject(
        r#"<svg viewBox="0 0 24 24"><script>alert(1)</script></svg>"#,
        "script",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1" onclick="x"/></svg>"#,
        "event attr",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1" style="fill:red"/></svg>"#,
        "style attr",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1" transform="scale(2)"/></svg>"#,
        "transform",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1" fill="url(#g)"/></svg>"#,
        "url()",
    );
    reject(
        r##"<svg viewBox="0 0 24 24"><use href="#x"/></svg>"##,
        "use href",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><image href="a.png"/></svg>"#,
        "image",
    );
    reject(r#"<!DOCTYPE svg><svg viewBox="0 0 24 24"/>"#, "DTD");
    reject(
        r#"<svg xmlns="http://evil.example" viewBox="0 0 24 24"/>"#,
        "namespace",
    );
    reject(
        r#"<svg viewBox="0 0 24 24" width="10"/><svg/>"#,
        "trailing content",
    );
    reject(r#"<html viewBox="0 0 24 24"/>"#, "root element");
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1"/></svg>extra"#,
        "trailing text",
    );
    reject(r#"<svg viewBox="0 0 0 24"/>"#, "invalid viewBox");
    reject(r#"<svg viewBox="0 0 600 24"/>"#, "oversized viewBox");
    reject(
        r#"<svg viewBox="0 0 24 24"><rect width="-1" height="2"/></svg>"#,
        "negative rect",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><polyline points="1,2 3"/></svg>"#,
        "odd points",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path stroke-width="17" d="M0 0H1"/></svg>"#,
        "stroke width",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H1" stroke-width="-1"/></svg>"#,
        "negative stroke width",
    );
    reject(
        &format!(
            r#"<svg viewBox="0 0 24 24">{}</svg>"#,
            "<g>".repeat(17) + &"</g>".repeat(17)
        ),
        "deep nesting",
    );
    let many = (0..129)
        .map(|_| "<rect x='1' y='1' width='1' height='1'/>")
        .collect::<String>();
    reject(
        &format!(r#"<svg viewBox="0 0 24 24">{many}</svg>"#),
        "too many elements",
    );
    reject(
        &format!(
            r#"<svg viewBox="0 0 24 24"><path d="{}"/></svg>"#,
            "M0 0".repeat(5000)
        ),
        "path data too long",
    );
    reject(
        &format!(
            "<svg viewBox='0 0 24 24'><!-- {} --></svg>",
            "x".repeat(70000)
        ),
        "too large",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0"/>"#,
        "unclosed svg",
    );
    reject(
        r#"<svg viewBox="0 0 24 24"><path d="M0 0" d="M1 1H2"/></svg>"#,
        "duplicate attr tolerated?",
    );
    let bad_num =
        parse_svg(r#"<svg viewBox="0 0 24 24"><rect x="1e9" width="1" height="1"/></svg>"#);
    assert!(bad_num.is_err());
}

#[test]
fn migration_skill_script_converts_all_v1_fixtures_to_valid_v2() {
    let scripts = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/skills/launchpad-plugin-migration/scripts");
    if !scripts.join("migrate_manifest.py").is_file() {
        eprintln!(
            "SKIP: migration skill scripts not found at {}",
            scripts.display()
        );
        return;
    }
    let python = std::process::Command::new("python")
        .arg("--version")
        .output();
    if python.is_err() {
        eprintln!("SKIP: python is not available; cannot run migration script fixtures test");
        return;
    }
    let fixtures: Vec<_> = std::fs::read_dir(scripts.join("fixtures"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    assert_eq!(fixtures.len(), 6, "expected six v1 fixtures");
    let tmp = std::env::temp_dir().join(format!("lp_migration_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    for fixture in &fixtures {
        let raw = std::fs::read_to_string(fixture).unwrap();
        let kind =
            inspect_manifest_text(&raw).unwrap_or_else(|e| panic!("{}: {e}", fixture.display()));
        assert!(
            matches!(kind, ManifestKind::LegacyV1(_)),
            "{} must be recognized as legacy v1",
            fixture.display()
        );
        let out = tmp.join(fixture.file_name().unwrap());
        let output = std::process::Command::new("python")
            .arg(scripts.join("migrate_manifest.py"))
            .arg(fixture)
            .arg("-o")
            .arg(&out)
            .output()
            .expect("run migrate_manifest.py");
        assert!(
            output.status.success(),
            "{} migration failed: {}",
            fixture.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        let converted = std::fs::read_to_string(&out).unwrap();
        match inspect_manifest_text(&converted) {
            Ok(ManifestKind::V2(manifest)) => {
                validate_manifest(&manifest)
                    .unwrap_or_else(|e| panic!("{}: {e}", fixture.display()));
                assert!(
                    !converted.contains("\"Id\""),
                    "PascalCase keys remain in {}",
                    fixture.display()
                );
            }
            other => panic!(
                "{} conversion is not valid v2: {other:?}",
                fixture.display()
            ),
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);

    // Also run the skill's own unittest suite.
    let own = std::process::Command::new("python")
        .current_dir(&scripts)
        .arg("test_migrate_manifest.py")
        .output()
        .expect("run skill unittest");
    assert!(
        own.status.success(),
        "test_migrate_manifest.py failed: {}",
        String::from_utf8_lossy(&own.stderr)
    );
}
