use lp_platform::tray::{TrayCommand, TrayService};
use winit::event_loop::EventLoopProxy;

use super::{LaunchPadApp, UserEvent};

pub(super) fn setup_tray(
    assets_ico: &'static [u8],
    proxy: &EventLoopProxy<UserEvent>,
) -> Option<TrayService> {
    let proxy_tray = proxy.clone();
    TrayService::new(assets_ico, move |_| {
        let _ = proxy_tray.send_event(UserEvent::BackgroundWake);
    })
    .ok()
}

impl LaunchPadApp {
    pub(super) fn poll_tray(&mut self, ctx: &egui::Context) {
        let tray_cmds: Vec<TrayCommand> = self
            .tray
            .as_ref()
            .map(|t| t.receiver().try_iter().collect())
            .unwrap_or_default();
        for cmd in tray_cmds {
            match cmd {
                TrayCommand::ToggleMain => self.toggle_main(ctx),
                TrayCommand::RightClick { x_px, y_px } => {
                    self.pending_open_tray_menu = Some((x_px, y_px));
                }
            }
        }
    }
}
