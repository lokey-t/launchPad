use lp_core::config::{AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig};

pub(super) fn build_showcase_config(theme_mode: &str) -> LauncherConfig {
    let mut cfg = LauncherConfig::default();
    if theme_mode == "Dark" {
        cfg.theme = "Dark".to_string();
        let mut p = lp_core::theme::presets()[1].clone();
        p.material = "Frosted".to_string();
        cfg.global_theme = Some(p);
    } else {
        cfg.theme = "Light".to_string();
        let mut p = lp_core::theme::presets()[0].clone();
        p.material = "Frosted".to_string();
        cfg.global_theme = Some(p);
    }

    let make_item = |name: &str, path: &str| {
        let mut item = AppItem::new(name);
        item.path = Some(path.to_string());
        item
    };

    let mut folder = AppFolder::new("系统工具套件");
    for (n, p) in [
        ("记事本", r"C:\Windows\System32\notepad.exe"),
        ("计算器", r"C:\Windows\System32\calc.exe"),
        ("画图", r"C:\Windows\System32\mspaint.exe"),
        ("命令提示符", r"C:\Windows\System32\cmd.exe"),
        ("任务管理器", r"C:\Windows\System32\taskmgr.exe"),
        (
            "PowerShell",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        ),
    ] {
        folder.items.push(make_item(n, p));
    }

    let mut common = AppCategory::new("常用");
    common.entries.push(AppEntry::Folder(folder));
    common.entries.push(AppEntry::App(make_item(
        "记事本",
        r"C:\Windows\System32\notepad.exe",
    )));
    common.entries.push(AppEntry::App(make_item(
        "计算器",
        r"C:\Windows\System32\calc.exe",
    )));
    common.entries.push(AppEntry::App(make_item(
        "画图",
        r"C:\Windows\System32\mspaint.exe",
    )));
    common
        .entries
        .push(AppEntry::App(make_item("写字板", r"C:\Windows\write.exe")));

    let mut dev = AppCategory::new("开发");
    dev.entries.push(AppEntry::App(make_item(
        "cmd",
        r"C:\Windows\System32\cmd.exe",
    )));
    dev.entries.push(AppEntry::App(make_item(
        "Windows PowerShell",
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
    )));
    dev.entries.push(AppEntry::App(make_item(
        "注册表编辑器",
        r"C:\Windows\regedit.exe",
    )));
    dev.entries.push(AppEntry::App(make_item(
        "资源管理器",
        r"C:\Windows\explorer.exe",
    )));

    let mut design = AppCategory::new("设计");
    design.entries.push(AppEntry::App(make_item(
        "截图工具",
        r"C:\Windows\System32\SnippingTool.exe",
    )));
    design.entries.push(AppEntry::App(make_item(
        "字符映射表",
        r"C:\Windows\System32\charmap.exe",
    )));

    cfg.categories = vec![common, dev, design];
    lp_core::entries::normalize_order(&mut cfg);
    cfg
}

pub(super) fn build_5000_benchmark_config() -> LauncherConfig {
    let mut cfg = LauncherConfig::default();
    let sample_paths = [
        r"C:\Windows\System32\notepad.exe",
        r"C:\Windows\System32\calc.exe",
        r"C:\Windows\System32\mspaint.exe",
        r"C:\Windows\System32\cmd.exe",
    ];
    let per_category = if std::env::var("LAUNCHPAD_PERF_COUNT").as_deref() == Ok("100") {
        20
    } else {
        1000
    };
    for c_idx in 0..5usize {
        let mut cat = AppCategory::new(format!("BenchCat{}", c_idx + 1));
        for e_idx in 0..per_category {
            let mut item = AppItem::new(format!("App_{}_{}", c_idx + 1, e_idx + 1));
            item.path = Some(sample_paths[(c_idx + e_idx) % sample_paths.len()].to_string());
            cat.entries.push(AppEntry::App(item));
        }
        cfg.categories.push(cat);
    }
    lp_core::entries::normalize_order(&mut cfg);
    cfg
}
