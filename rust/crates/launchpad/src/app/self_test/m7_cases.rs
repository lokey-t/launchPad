use crossbeam_channel::{Sender, bounded};
use lp_plugins::pages::browser::PageStatus;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;

use super::{
    PopupCaptureKind, SelfTestCmd, SelfTestPreset, build_showcase_config, selftest_packages_dir,
};
use crate::{
    app::{LaunchPadApp, UserEvent},
    ui::main_window::MainWindowState,
};

impl LaunchPadApp {
    pub(super) fn show_test_desk(&mut self, theme: &str) {
        let Some(dir) = selftest_packages_dir() else {
            return;
        };
        if theme == "Light" {
            if self
                .plugin_host
                .install(&dir.join("launchpad.category-desk.qdtplugin"))
                .is_err()
            {
                return;
            }
            let _ = self
                .plugin_host
                .set_enabled("launchpad.category-desk", true);
        }
        let mut config = build_showcase_config(theme);
        config.animation_mode = "Off".into();
        let Some(category) = config.categories.first_mut() else {
            return;
        };
        category.plugin_page = Some("plugin:launchpad.category-desk:desk".into());
        let id = category.id.clone();
        self.state = MainWindowState::new(config, theme == "Dark");
        self.state.active_category_id = Some(id);
        self.state.attach_plugin_host(self.plugin_host.clone());
        self.handle.activate();
    }
}

pub(super) fn run(tx: &Sender<SelfTestCmd>, proxy: &EventLoopProxy<UserEvent>) {
    if !selftest_packages_dir()
        .is_some_and(|dir| dir.join("launchpad.category-desk.qdtplugin").is_file())
    {
        return;
    }
    let run = |cmd: &dyn Fn(Sender<()>) -> SelfTestCmd| {
        let (done, reply) = bounded(1);
        let _ = tx.send(cmd(done));
        let _ = proxy.send_event(UserEvent::SelfTestWake);
        let _ = reply.recv_timeout(Duration::from_secs(5));
    };
    let capture = |file: &str| {
        run(&|ack| SelfTestCmd::CaptureNamed {
            filename: format!("{file}.png"),
            label: file.into(),
            ack,
        })
    };
    // Establish the unbound process baseline before WebView2 starts.
    std::thread::sleep(Duration::from_millis(1200));
    capture("m7_unbound");
    for theme in ["Light", "Dark"] {
        run(&|ack| SelfTestCmd::ApplyPreset {
            preset: SelfTestPreset::M7Desk(theme),
            ack,
        });
        if theme == "Light" {
            capture("m7_loading");
        }
        let start = Instant::now();
        let status = loop {
            let (ack, reply) = bounded(1);
            let _ = tx.send(SelfTestCmd::QueryPage { ack });
            let _ = proxy.send_event(UserEvent::SelfTestWake);
            let status = reply.recv_timeout(Duration::from_secs(2)).ok().flatten();
            if !matches!(status, None | Some(PageStatus::Loading))
                || start.elapsed() > Duration::from_secs(21)
            {
                break status;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        run(&|ack| SelfTestCmd::RecordNote {
            line: format!(
                "m7_{theme}={status:?} elapsed_ms={}",
                start.elapsed().as_millis()
            ),
            ack,
        });
        if status == Some(PageStatus::Ready) {
            std::thread::sleep(Duration::from_millis(650));
            capture(&format!("m7_desk_{}", theme.to_ascii_lowercase()));
            if theme == "Light" {
                std::thread::sleep(Duration::from_millis(1200));
            }
        }
    }
    run(&|ack| SelfTestCmd::CapturePopup {
        kind: PopupCaptureKind::PagePicker,
        filename: "m7_picker.png".into(),
        label: "m7_picker".into(),
        ack,
    });
    run(&|ack| SelfTestCmd::ApplyPreset {
        preset: SelfTestPreset::M7Fallback,
        ack,
    });
    std::thread::sleep(Duration::from_millis(300));
    capture("m7_fallback");
    run(&|ack| SelfTestCmd::ApplyPreset {
        preset: SelfTestPreset::ShowcaseLight,
        ack,
    });
}
