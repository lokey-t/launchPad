use super::*;
fn item(name: &str, data: &[u8]) -> File {
    File {
        path: name.into(),
        sha256: sha(data),
        size: data.len() as u64,
    }
}
#[test]
fn manifest_checks() {
    assert_eq!(version("V2.0"), Some([2, 0, 0, 0]));
    for bad in ["2", "2.0-beta1", "v.2.0", "2.0.0.0.0"] {
        assert_eq!(version(bad), None)
    }
    let mut m = Manifest {
        format: 2,
        base_version: "2.0".into(),
        version: "2.1".into(),
        flavor: "native".into(),
        runtime: "win-x64".into(),
        bundle: Bundle {
            asset: "LaunchPad-delta-2.0-to-2.1-win-x64-native.zip".into(),
            size: 3,
            sha256: sha(b"zip"),
            paths: vec![APP.into()],
        },
        files: vec![item(APP, b"new"), item(DLL, b"old")],
    };
    let validate = |m: &Manifest| m.validate([2, 0, 0, 0], [2, 1, 0, 0]);
    validate(&serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap()).unwrap();
    assert!(m.validate([1, 0, 0, 0], [2, 1, 0, 0]).is_err());
    m.bundle.paths.push(APP.into());
    assert!(validate(&m).is_err());
    m.bundle.paths.pop();
    for name in [
        "../LaunchPad.exe",
        "C:/bad.exe",
        "data/config.json",
        "x.dll",
        "a\\b.dll",
        "CON.exe",
        "LaunchPad.exe:alt",
    ] {
        m.files[1].path = name.into();
        assert!(validate(&m).is_err());
    }
}
#[test]
fn rollback_and_migration() -> Result<()> {
    let root = std::env::temp_dir().join(format!("lp-install-{}", Uuid::new_v4()));
    let data = root.join("data");
    let stage = root.join("stage");
    let files = stage.join("files");
    fs::create_dir_all(&files)?;
    fs::write(root.join(APP), "old")?;
    fs::write(files.join(APP), "new")?;
    fs::write(files.join(DLL), "bad")?;
    let plan = vec![item(APP, b"new"), item(DLL, b"good")];
    assert!(install(&root, &stage, &plan).is_err());
    assert_eq!(fs::read(root.join(APP))?, b"old");
    fs::rename(stage.join("rollback"), stage.join("previous"))?;
    fs::write(files.join(DLL), "good")?;
    install(&root, &stage, &plan)?;
    assert_eq!(fs::read(root.join(APP))?, b"new");
    fs::create_dir(root.join("runtime"))?;
    fs::write(root.join("runtime/LaunchPad.dll"), "v1")?;
    assert!(!migrate(&root, &data)?);
    fs::write(root.join("runtime/coreclr.dll"), "v1")?;
    fs::write(root.join("LaunchPad.deps.json"), "old")?;
    fs::write(root.join("other.deps.json"), "keep")?;
    assert!(migrate(&root, &data)?);
    assert!(!root.join("runtime").exists());
    assert!(!root.join("LaunchPad.deps.json").exists());
    assert!(root.join("other.deps.json").exists() && root.join(APP).exists());
    fs::remove_dir_all(root)?;
    Ok(())
}
