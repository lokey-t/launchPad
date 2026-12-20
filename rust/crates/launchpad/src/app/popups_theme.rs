use std::path::Path;
use std::time::Instant;

use lp_platform::dialogs::{pick_background_file, pick_export_theme_file, pick_import_theme_file};
use lp_platform::window::PositionMode;
use lp_render::Renderer;
use lp_services::THEME_PRESET_EXTENSION;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use crate::ui::theme_center::{
    THEME_CENTER_HEIGHT_DIP, THEME_CENTER_WIDTH_DIP, ThemeCenterHostAction, ThemeCenterWindowState,
    ThemeScope,
};

use super::popup_host::{CLEAR_TRANSPARENT, PopupHost};
use super::popups::PopupsManager;
use super::{LaunchPadApp, UserEvent};

pub struct ThemeCenterPopup {
    pub(crate) popup: PopupHost,
    pub state: ThemeCenterWindowState,
}

impl PopupsManager {
    pub fn open_theme_center(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        initial_category_id: Option<&str>,
        import_preset_path: Option<&Path>,
    ) -> anyhow::Result<()> {
        if let Some(existing) = self.theme_center.as_mut() {
            if let Some(cid) = initial_category_id
                && app.state.config.categories.iter().any(|c| c.id == cid)
            {
                existing.state.load_scope(
                    &app.state.config,
                    ThemeScope::Category(cid.to_string()),
                    app.env.system_dark,
                );
            }
            if let Some(import_path) = import_preset_path {
                existing
                    .state
                    .import_preset_from_path(&app.env.data_dir, import_path);
            }
            existing.popup.handle.show();
            existing.popup.handle.activate();
            existing.popup.schedule_at(Instant::now());
            return Ok(());
        }

        let mut popup = PopupHost::new(
            event_loop,
            renderer,
            proxy,
            "LaunchPad",
            THEME_CENTER_WIDTH_DIP,
            THEME_CENTER_HEIGHT_DIP,
        )?;
        popup.handle.apply_position(
            PositionMode::Center,
            None,
            None,
            (
                f64::from(THEME_CENTER_WIDTH_DIP),
                f64::from(THEME_CENTER_HEIGHT_DIP),
            ),
        );

        let mut state = ThemeCenterWindowState::new(
            &app.state.config,
            initial_category_id,
            app.env.system_dark,
            &app.env.data_dir,
        );
        if let Some(import_path) = import_preset_path {
            state.import_preset_from_path(&app.env.data_dir, import_path);
        }
        let effective = state.effective_profile(&app.state.config, app.env.system_dark);
        state.glass_supported = popup.sync_backdrop_profile(&effective);

        self.theme_center = Some(ThemeCenterPopup { popup, state });
        let _ = self.render_theme_center(Some(event_loop), renderer, app, None)?;
        if let Some(tc) = &self.theme_center {
            tc.popup.handle.show();
            tc.popup.handle.activate();
        }
        Ok(())
    }

    pub(crate) fn close_theme_center(&mut self) {
        self.theme_center = None;
    }

    pub(crate) fn render_theme_center(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        capture_path: Option<&Path>,
    ) -> anyhow::Result<(bool, bool)> {
        let Some(tc) = self.theme_center.as_mut() else {
            return Ok((false, false));
        };

        tc.state.plugin_styles = crate::plugins::collect_styles(&app.plugin_host.list());
        let effective_before = tc
            .state
            .effective_profile(&app.state.config, app.env.system_dark);
        tc.state.glass_supported = tc.popup.sync_backdrop_profile(&effective_before);

        let mut action = ThemeCenterHostAction::None;
        let system_dark = app.env.system_dark;
        let data_dir = app.env.data_dir.clone();

        let frame_out = tc.popup.host.run_frame(
            renderer,
            event_loop,
            CLEAR_TRANSPARENT,
            capture_path,
            |ui| {
                action = tc.state.ui(ui, &app.state.config, system_dark, &data_dir);
            },
        )?;

        if frame_out.device_lost {
            return Ok((true, false));
        }

        // Sync backdrop immediately if user switched Solid/Frosted or Light/Dark during the frame
        if let Some(tc) = self.theme_center.as_mut() {
            let effective_after = tc
                .state
                .effective_profile(&app.state.config, app.env.system_dark);
            tc.state.glass_supported = tc.popup.sync_backdrop_profile(&effective_after);
        }

        let mut close_now = false;
        let mut main_repaint = false;
        let main_ctx = app.icon_loader_ctx().clone();

        match action {
            ThemeCenterHostAction::None => {}
            ThemeCenterHostAction::StartDragMove => {
                if let Some(tc) = &self.theme_center {
                    tc.popup
                        .host
                        .egui_ctx()
                        .send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
            ThemeCenterHostAction::PickBackgroundFile => {
                let owner = self.theme_center.as_ref().map(|t| t.popup.handle);
                if let Ok(Some(chosen)) = app.with_os_dialog(|| pick_background_file(owner))
                    && let Some(tc) = self.theme_center.as_mut()
                {
                    tc.state.set_background_path(Some(chosen));
                    tc.popup.schedule_at(Instant::now());
                }
            }
            ThemeCenterHostAction::PickImportPresetFile => {
                let owner = self.theme_center.as_ref().map(|t| t.popup.handle);
                if let Ok(Some(chosen)) = app.with_os_dialog(|| pick_import_theme_file(owner))
                    && let Some(tc) = self.theme_center.as_mut()
                {
                    tc.state.import_preset_from_path(&data_dir, &chosen);
                    tc.popup.schedule_at(Instant::now());
                }
            }
            ThemeCenterHostAction::PickExportPresetFile { preset } => {
                let owner = self.theme_center.as_ref().map(|t| t.popup.handle);
                let default_name = format!("LaunchPad-theme{THEME_PRESET_EXTENSION}");
                if let Ok(Some(dest)) =
                    app.with_os_dialog(|| pick_export_theme_file(owner, &default_name))
                    && let Some(tc) = self.theme_center.as_mut()
                {
                    tc.state.export_preset_to_path(&data_dir, &preset, &dest);
                    tc.popup.schedule_at(Instant::now());
                }
            }
            ThemeCenterHostAction::CommitSave { close_after } => {
                let saved_ok = if let Some(tc) = self.theme_center.as_mut() {
                    let saver = &app.saver;
                    tc.state
                        .commit_save_to_config(&mut app.state.config, &data_dir, |cfg| {
                            saver.save_now_checked(cfg)
                        })
                } else {
                    false
                };
                if saved_ok {
                    app.refresh_main_after_settings(&main_ctx);
                    if let Some(s) = self.settings.as_mut() {
                        s.popup
                            .sync_backdrop(&app.state.config, app.env.system_dark);
                        s.popup.schedule_at(Instant::now());
                    }
                    main_repaint = true;
                    if close_after {
                        close_now = true;
                    }
                }
                if let Some(tc) = self.theme_center.as_mut() {
                    tc.popup.schedule_at(Instant::now());
                }
            }
            ThemeCenterHostAction::CommitResetDefaultTheme => {
                if let Some(tc) = self.theme_center.as_mut() {
                    tc.state
                        .execute_reset_default_theme(&mut app.state.config, app.env.system_dark);
                    let effective = tc
                        .state
                        .effective_profile(&app.state.config, app.env.system_dark);
                    tc.state.glass_supported = tc.popup.sync_backdrop_profile(&effective);
                    tc.popup.schedule_at(Instant::now());
                }
                app.saver.save_now_sync(&app.state.config);
                app.refresh_main_after_settings(&main_ctx);
                if let Some(s) = self.settings.as_mut() {
                    s.popup
                        .sync_backdrop(&app.state.config, app.env.system_dark);
                    s.popup.schedule_at(Instant::now());
                }
                main_repaint = true;
            }
            ThemeCenterHostAction::CloseCancel => {
                close_now = true;
            }
        }

        if close_now {
            self.close_theme_center();
            return Ok((false, main_repaint));
        }

        if let Some(tc) = self.theme_center.as_mut() {
            tc.popup.schedule_delay(frame_out.repaint_delay);
        }

        Ok((false, main_repaint))
    }
}
