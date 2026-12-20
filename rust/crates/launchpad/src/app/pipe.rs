use std::time::Instant;

use egui::Pos2;
use lp_platform::drop_target::{DropTargetEvent, DropTargetHost};
use lp_platform::single_instance::{PipeCommand, PipeServer};
use lp_platform::window::WindowHandle;
use winit::event_loop::EventLoopProxy;

use super::{LaunchPadApp, UserEvent};

pub(super) fn setup_pipe_and_drop(
    pipe_name: &str,
    handle: WindowHandle,
    proxy: &EventLoopProxy<UserEvent>,
) -> (Option<PipeServer>, Option<DropTargetHost>) {
    let proxy_pipe = proxy.clone();
    let pipe_server = PipeServer::start(pipe_name, move |_| {
        let _ = proxy_pipe.send_event(UserEvent::BackgroundWake);
    })
    .ok();

    let proxy_drop = proxy.clone();
    let drop_target = DropTargetHost::register(handle, move || {
        let _ = proxy_drop.send_event(UserEvent::BackgroundWake);
    })
    .ok();

    (pipe_server, drop_target)
}

impl LaunchPadApp {
    /// Returns `true` when exit was requested via pipe (`ExitForUpdate`).
    pub(super) fn poll_pipe_and_drop(&mut self, ctx: &egui::Context) -> bool {
        let pipe_cmds: Vec<PipeCommand> = self
            .pipe_server
            .as_ref()
            .map(|p| p.receiver().try_iter().collect())
            .unwrap_or_default();
        for cmd in pipe_cmds {
            match cmd {
                PipeCommand::ShowMain => self.show_main(ctx),
                PipeCommand::ExitForUpdate => {
                    self.request_exit();
                    return true;
                }
                PipeCommand::Add(p) => {
                    self.show_main(ctx);
                    self.state.import_explorer_or_dialog_paths(
                        &[p],
                        true,
                        &mut self.launcher,
                        &self.env,
                    );
                    if self.state.take_config_dirty() {
                        self.saver.queue_save(&self.state.config);
                    }
                }
                PipeCommand::OpenAssociated(p) => {
                    if super::is_theme_preset_archive(&p) {
                        self.pending_open_theme_center = Some(super::ThemeCenterOpenRequest {
                            initial_category_id: None,
                            import_preset_path: Some(p),
                        });
                    } else if super::is_plugin_package(&p) {
                        self.pending_open_plugin_settings = true;
                        self.pending_open_settings = true;
                        self.pending_import_plugin_file = Some(p);
                    } else {
                        self.pending_open_settings = true;
                        self.backups.enqueue(lp_services::backup::Action::Import(p));
                    }
                }
            }
        }

        let drop_events: Vec<DropTargetEvent> = self
            .drop_target
            .as_ref()
            .map(|d| d.receiver().try_iter().collect())
            .unwrap_or_default();
        for ev in drop_events {
            match ev {
                DropTargetEvent::Enter { pos_dip } | DropTargetEvent::Over { pos_dip } => {
                    self.state.update_external_drag_over(
                        Pos2::new(pos_dip.0, pos_dip.1),
                        &self.env,
                        Instant::now(),
                    );
                }
                DropTargetEvent::Leave => {
                    self.state.cancel_external_drag();
                }
                DropTargetEvent::Drop { pos_dip, paths } => {
                    self.state.handle_external_drop(
                        Pos2::new(pos_dip.0, pos_dip.1),
                        paths,
                        &mut self.launcher,
                        &self.env,
                    );
                    if self.state.take_config_dirty() {
                        self.saver.queue_save(&self.state.config);
                    }
                }
            }
        }

        if let Some(dt) = &self.drop_target {
            dt.set_accept_drop(self.state.accepts_external_drop());
        }

        false
    }
}
