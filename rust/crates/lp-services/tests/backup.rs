use anyhow::Result;
use lp_core::{
    backup_format::{Snapshot, safe_relative},
    config::{self, LauncherConfig},
};
use lp_services::backup::Store;
use std::{
    fs,
    io::{Cursor, Write},
    path::PathBuf,
};
use zip::{ZipWriter, write::SimpleFileOptions};
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> Temp {
    let path = std::env::temp_dir().join(format!("lp-backup-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&path).unwrap();
    Temp(path)
}
fn archive(items: &[(&str, &str)]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in items {
        zip.start_file(*name, SimpleFileOptions::default())?;
        zip.write_all(data.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}
#[test]
fn legacy_and_malformed_inputs() -> Result<()> {
    let config = ("config.json", r#"{"Categories":[]}"#);
    let template = (
        "manifest.json",
        r#"{"Format":"LaunchPad.Backup","FormatVersion":1,"Version":"0.99","CreatedUtc":"2026-01-01T00:00:00Z"}"#,
    );
    for items in [vec![config], vec![config, template]] {
        let mut snap = Snapshot::read(Cursor::new(archive(&items)?))?;
        assert!(snap.plugins.is_none());
        let temp = fixture();
        let cfg = snap.materialize(&temp.0)?;
        assert_eq!(cfg.icon_size, "Medium");
        assert!(!cfg.auto_backup);
    }
    for items in [
        vec![config, ("assets/../../escape", "x")],
        vec![config, ("CONFIG.JSON", "{}")],
        vec![config, ("plugins/Data/x", "x")],
        vec![(
            "config.json",
            r#"{"Categories":[],"CustomIconPath":"qdtasset:assets/missing.ico"}"#,
        )],
        vec![
            config,
            (
                "manifest.json",
                r#"{"Format":"LaunchPad.Backup","FormatVersion":2,"PluginSnapshotVersion":1}"#,
            ),
            ("plugins/Data/../LaunchPad.exe", "x"),
        ],
    ] {
        assert!(Snapshot::read(Cursor::new(archive(&items)?)).is_err())
    }
    for name in ["/abs", "a\\b", "a/COM1.ico", "a/..", "c:/x", "a/x.", "a//b"] {
        assert!(!safe_relative(name))
    }
    Ok(())
}

#[test]
fn snapshots_round_trip_and_transactional_restore() -> Result<()> {
    let temp = fixture();
    let data = &temp.0;
    let state = data.join("Plugins/Data/demo/state.json");
    let script = data.join("Plugins/Packages/demo/plugin.json");
    let storage = data.join("Plugins/WebProfiles/demo/LaunchPadStorage/abc.json");
    let cookie = data.join("Plugins/WebProfiles/demo/Default/Cookies");
    for f in [&state, &script, &storage, &cookie] {
        fs::create_dir_all(f.parent().unwrap())?;
        fs::write(f, r#"{"FutureField":123}"#)?;
    }
    let asset = data.join("icon.png");
    fs::write(&asset, b"picture")?;
    let cfg=config::from_json(&serde_json::json!({"Categories":[{"Id":"cat","Name":"C","PluginPage":"plugin:demo:desk","Entries":[
        {"kind":"app","Name":"test","Path":"C:\\example.exe","CustomIconPath":asset},
        {"kind":"future","Name":"future","Id":"future-id","New":true}]}],
        "GlobalOrder":["future-id"],"FutureSetting":{"Enabled":true},
        "GlobalTheme":{"BackgroundPath":asset,"FutureEffect":42,"IconBorderMode":"plugin:demo:glow","IconEffects":{"plugin:demo:glow":{"Strength":0.7,"FutureParameter":42}}}
    }).to_string())?;
    let mut store = Store::new(data.clone());
    let p = store.create(&cfg, "原始")?;
    assert!(p.saved);
    let dest = data.join("copy.qdtbackup");
    store.export(&p, &dest)?;
    let snap = Snapshot::read(fs::File::open(&dest)?)?;
    assert_eq!(snap.assets.len(), 1);
    assert_eq!(snap.plugins.unwrap().len(), 3);
    let mut imported = store.import(&dest)?;
    assert!(imported.saved);
    imported.name = "new".into();
    store.update(&imported)?;
    assert!(store.list()?.iter().any(|p| p.name == "new"));
    fs::remove_file(&asset)?;
    fs::write(&state, "rollback")?;
    assert!(
        store
            .restore(Some(&p), &cfg, |_| anyhow::bail!("commit failed"))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&state)?, "rollback");
    let legacy = data.join("old.qdtbackup");
    fs::write(
        &legacy,
        archive(&[("config.json", r#"{"Categories":[]}"#)])?,
    )?;
    let old = store.import(&legacy)?;
    store.restore(Some(&old), &cfg, |_| Ok(()))?;
    assert_eq!(fs::read_to_string(&state)?, "rollback");
    store.restore(None, &cfg, |_| Ok(()))?;
    assert!(!state.exists() && !script.exists());
    let restored = store.restore(Some(&imported), &cfg, |_| Ok(()))?;
    assert!(fs::read_to_string(&state)?.contains("FutureField"));
    assert!(
        script.exists()
            && !cookie.exists()
            && data
                .join("Plugins/WebProfiles/demo/LaunchPadRestore/abc.json")
                .exists()
    );
    let json: serde_json::Value = serde_json::from_str(&config::to_json(&restored))?;
    assert_eq!(json["Categories"][0]["PluginPage"], "plugin:demo:desk");
    assert_eq!(
        json["Categories"][0]["Entries"][0]["Path"],
        r"C:\example.exe"
    );
    assert_eq!(json["GlobalTheme"]["FutureEffect"], 42);
    assert_eq!(
        json["GlobalTheme"]["IconEffects"]["plugin:demo:glow"]["FutureParameter"],
        42
    );
    assert_eq!(json["Categories"][0]["Entries"][1]["New"], true);
    assert_eq!(json["FutureSetting"]["Enabled"], true);
    assert!(
        json["GlobalOrder"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "future-id")
    );
    for file in [
        &json["GlobalTheme"]["BackgroundPath"],
        &json["Categories"][0]["Entries"][0]["CustomIconPath"],
    ] {
        assert_eq!(fs::read(file.as_str().unwrap())?, b"picture")
    }
    store.delete(&imported)?;
    assert!(!store.list()?.iter().any(|p| p.id == imported.id));
    Ok(())
}

#[test]
fn retention_and_change_detection() -> Result<()> {
    let temp = fixture();
    let mut store = Store::new(temp.0.clone());
    let mut cfg = LauncherConfig {
        auto_backup: true,
        ..Default::default()
    };
    assert!(store.automatic(&cfg)?);
    assert!(!store.automatic(&cfg)?);
    let mut first = store.list()?.pop().unwrap();
    first.saved = true;
    store.update(&first)?;
    for i in 0..32 {
        cfg.extra.insert("Test".into(), i.into());
        assert!(store.automatic(&cfg)?);
    }
    let list = store.list()?;
    assert_eq!(list.iter().filter(|p| !p.saved).count(), 30);
    assert!(list.iter().any(|p| p.id == first.id));
    let dir = temp.0.join("Plugins/Data/demo");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("state.json"), "abc")?;
    assert!(store.automatic(&cfg)?);
    let asset = temp.0.join("test.png");
    cfg.extra
        .insert("CustomIconPath".into(), serde_json::json!(asset));
    fs::write(&asset, "abc")?;
    assert!(store.automatic(&cfg)?);
    fs::write(&asset, "def")?;
    assert!(store.automatic(&cfg)?);
    cfg.auto_backup = false;
    assert!(!store.automatic(&cfg)?);
    Ok(())
}
