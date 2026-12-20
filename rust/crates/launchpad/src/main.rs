#![windows_subsystem = "windows"]

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

use launchpad::app::{AppBootstrap, AppRunner, UserEvent};
use lp_core::config::{self, LoadStatus};
use lp_core::i18n::{set_language, t};
use lp_platform::args::parse_current_args;
use lp_platform::paths;
use lp_platform::single_instance::{
    DEFAULT_MUTEX_NAME, InstanceLock, PipeCommand, acquire_single_instance, default_pipe_name,
    forward_command,
};
use lp_platform::startup::run_configuration_helper;
use lp_platform::system::{show_error_box, show_info_box, show_warning_box};
use time::OffsetDateTime;
use winit::event_loop::EventLoop;

static ASSETS_APP_ICO: &[u8] = include_bytes!("../../../../Assets/app.ico");

fn write_crash_log(msg: &str) {
    let now = OffsetDateTime::now_utc();
    let ts = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let log_path = paths::crash_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = writeln!(f, "[{ts}] {msg}\r\n");
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}");
        write_crash_log(&msg);
        show_error_box("LaunchPad", &format!("发生未处理的错误：{msg}"));
    }));
}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = run_configuration_helper(&raw_args) {
        std::process::exit(code);
    }

    if let [mode, path] = raw_args.as_slice()
        && mode == "--apply-update"
    {
        if let Err(err) =
            lp_services::update::apply_update(std::path::Path::new(path), &paths::data_dir())
        {
            show_error_box("LaunchPad", &format!("更新失败，{err}"));
            std::process::exit(1);
        }
        return;
    }
    if raw_args == ["--request-exit"] {
        if matches!(
            acquire_single_instance(DEFAULT_MUTEX_NAME),
            Ok(InstanceLock::Primary(_))
        ) {
            return;
        }
        if forward_command(&default_pipe_name(), &PipeCommand::ExitForUpdate).is_ok() {
            for _ in 0..150 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if matches!(
                    acquire_single_instance(DEFAULT_MUTEX_NAME),
                    Ok(InstanceLock::Primary(_))
                ) {
                    return;
                }
            }
        }
        std::process::exit(1)
    }
    let startup_instant = Instant::now();
    install_panic_hook();

    let args = parse_current_args();
    let migration_test = raw_args == ["--verify-migration"]
        && std::env::var_os("LAUNCHPAD_DATA_DIR").is_some()
        && std::env::var_os("LAUNCHPAD_NO_REGISTER").is_some();
    let (mutex_name, pipe_name) = if args.self_test || migration_test {
        let pid = std::process::id();
        (
            format!("LaunchPad_SelfTest_{pid}"),
            format!("LaunchPad.SelfTest.{pid}"),
        )
    } else {
        (DEFAULT_MUTEX_NAME.to_string(), default_pipe_name())
    };

    let _instance_guard = match acquire_single_instance(&mutex_name) {
        Ok(InstanceLock::Primary(guard)) => guard,
        Ok(InstanceLock::Secondary) => {
            if let Some(import_path) = &args.add_to_launchpad {
                if forward_command(&pipe_name, &PipeCommand::Add(import_path.clone())).is_err() {
                    show_info_box("LaunchPad", t("暂时无法添加文件，请稍后重试。"));
                }
                return;
            }
            if let Some(assoc_path) = &args.associated_file
                && forward_command(&pipe_name, &PipeCommand::OpenAssociated(assoc_path.clone()))
                    .is_ok()
            {
                return;
            }
            if !args.autostart && forward_command(&pipe_name, &PipeCommand::ShowMain).is_err() {
                show_info_box("LaunchPad", "暂时无法唤起主界面，请稍后重试。");
            }
            return;
        }
        Err(err) => {
            show_error_box("LaunchPad", &format!("单实例锁初始化失败：{err}"));
            return;
        }
    };

    let config_path = paths::config_path();
    let outcome = config::load(&config_path);
    if let LoadStatus::Corrupt { backup_path, error } = &outcome.status {
        let msg = match backup_path {
            Some(bak) => format!(
                "配置读取失败，原文件已备份至：{}\n本次使用默认配置。\n{error}",
                bak.display()
            ),
            None => "配置读取失败且无法备份，为保护原数据，本次运行不会保存配置。".to_string(),
        };
        show_warning_box("LaunchPad", &msg);
    }

    set_language(&outcome.config.language);
    if !args.self_test
        && let Ok(exe) = std::env::current_exe()
        && let Some(root) = exe.parent()
    {
        let root = root.to_path_buf();
        let data = paths::data_dir();
        if migration_test {
            if !matches!(lp_services::update::migrate(&root, &data), Ok(true)) {
                std::process::exit(2)
            }
            return;
        }
        let _ = std::thread::Builder::new()
            .name("lp-upgrade-cleanup".into())
            .spawn(move || {
                if let Err(err) = lp_services::update::finish_update(&data) {
                    show_warning_box("LaunchPad", &err.to_string());
                }
                if let Err(err) = lp_services::update::migrate(&root, &data) {
                    write_crash_log(&err.to_string());
                }
            });
    }

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(err) => {
            let msg = format!("事件循环初始化失败：{err}");
            write_crash_log(&msg);
            show_error_box("LaunchPad", &msg);
            return;
        }
    };
    let proxy = event_loop.create_proxy();

    let boot = AppBootstrap {
        config: outcome.config,
        config_path,
        save_blocked: outcome.save_blocked,
        args,
        pipe_name,
        startup_instant,
        assets_ico: ASSETS_APP_ICO,
    };

    let mut runner = AppRunner::new(boot, proxy);
    if let Err(err) = event_loop.run_app(&mut runner) {
        let msg = format!("界面运行失败：{err}");
        write_crash_log(&msg);
        show_error_box("LaunchPad", &msg);
    } else if let Some(err) = runner.take_fatal_error() {
        write_crash_log(&err);
        show_error_box("LaunchPad", &err);
    }
}
