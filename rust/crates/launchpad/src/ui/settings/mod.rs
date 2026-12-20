pub mod logic;
mod page_picker;
mod pages_appearance;
mod pages_general;
mod pages_manage;
mod pages_plugins;
pub mod widgets;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::Receiver;
use egui::{Align2, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppCategory, LauncherConfig};
use lp_core::i18n::t;
use lp_plugins::{InspectedPackage, PluginError, PluginHost};

use crate::ui::dialogs::{DialogOutcome, ModalDialog, PromptKind, render_modal_dialog};
use crate::ui::hotkey_dialog::{HotkeyCaptureDialog, HotkeyCaptureOutcome};
use crate::ui::settings::logic::{
    clear_all_entries_preserve_files, delete_category_preserve_files, rename_category,
    validate_category_hotkey, validate_global_hotkey,
};
use crate::ui::settings::pages_appearance::render_appearance_page;
use crate::ui::settings::pages_general::{render_general_page, render_hotkey_page};
use crate::ui::settings::pages_manage::{
    CategoryDragState, render_about_page, render_backup_page, render_manage_page,
};
use crate::ui::settings::pages_plugins::{
    PluginImportConfirm, render_plugin_import_confirm, render_plugins_page,
};
use crate::ui::settings::widgets::action_button;
use crate::ui::style::{ResolvedStyle, with_alpha};

pub const SETTINGS_WIDTH_DIP: f32 = 860.0;
pub const SETTINGS_HEIGHT_DIP: f32 = 680.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Hotkey,
    Appearance,
    Manage,
    Backup,
    Plugins,
    About,
}

impl SettingsPage {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Hotkey,
        Self::Appearance,
        Self::Manage,
        Self::Backup,
        Self::Plugins,
        Self::About,
    ];

    pub fn nav_label(self) -> &'static str {
        match self {
            Self::General => t("通用"),
            Self::Hotkey => t("快捷键"),
            Self::Appearance => t("外观与动效"),
            Self::Manage => t("分类管理"),
            Self::Backup => t("备份与恢复"),
            Self::Plugins => t("插件"),
            Self::About => t("关于"),
        }
    }

    pub fn heading(self) -> (&'static str, &'static str) {
        match self {
            Self::General => (t("通用"), t("设置启动方式，以及启动台的日常行为。")),
            Self::Hotkey => (t("快捷键"), t("从任何应用，一键回到启动台。")),
            Self::Appearance => (t("外观与动效"), t("选择适合你的视觉风格与操作节奏。")),
            Self::Manage => (t("分类管理"), t("整理分类，让常用工具各就其位。")),
            Self::Backup => (t("备份与恢复"), t("保留每一次整理，随时回到熟悉的启动台。")),
            Self::Plugins => (t("插件"), t("扩展搜索、菜单和快捷操作。")),
            Self::About => (t("关于 LaunchPad"), t("轻量、专注的桌面应用启动器。")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsHostAction {
    None,
    SuspendHotkeys,
    ReRegisterHotkeys,
    CommitGlobalHotkey {
        prev_mods: i32,
        prev_key: i32,
    },
    CommitCategoryHotkey {
        category_id: String,
        prev_mods: i32,
        prev_key: i32,
    },
    ApplyPosition,
    ApplyTheme,
    OpenThemeCenter,
    LanguageChanged,
    RefreshMainWindow,
    SaveConfig,
    ConfigureStartup {
        prev_auto: bool,
        prev_admin: bool,
        enabled: bool,
        administrator: bool,
    },
    ReopenOnboarding,
    FactoryReset,
    Backup(lp_services::backup::Action),
    CheckUpdates,
    DownloadUpdate,
    CancelUpdate,
    Later,
    IgnoreVersion(String),
    DoneAndClose,
    StartDragMove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsConfirmKind {
    RenameCategory(String),
    DeleteCategory(String),
    ClearAll,
    FactoryReset,
    EnablePlugin(String),
    UninstallPlugin(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CaptureTarget {
    Global,
    Category(String),
    Plugin(String),
}

pub struct SettingsWindowState {
    pub backup_points: Option<Vec<lp_services::backup::Point>>,
    pub backup_name: String,
    pub update: Option<(String, String, String, bool)>,
    pub backup_confirm: Option<lp_services::backup::Action>,
    pub backup_busy: bool,
    page_picker: Option<page_picker::Picker>,
    pub active_page: SettingsPage,
    pub hover_drag: logic::HoverDragState,
    pub startup_busy: bool,
    pub hotkey_status: String,
    pub selected_hotkey_cat_id: Option<String>,
    pub selected_manage_cat_id: Option<String>,
    pub category_drag: Option<CategoryDragState>,
    pub capture_dialog: Option<HotkeyCaptureDialog>,
    capture_target: Option<CaptureTarget>,
    pub modal: Option<ModalDialog>,
    pub pending_confirm: Option<SettingsConfirmKind>,
    pub notice: Option<(String, String)>,
    pub plugin_host: Option<Arc<PluginHost>>,
    pub plugin_generation: u64,
    pub plugin_confirm: Option<PluginImportConfirm>,
    pub plugin_install_rx: Option<Receiver<Result<(InspectedPackage, bool), PluginError>>>,
    pub plugin_busy: bool,
    pub plugin_setting_bufs: HashMap<(String, String), String>,
    pub plugin_saved_flash: Option<(String, Instant)>,
}

impl Default for SettingsWindowState {
    fn default() -> Self {
        Self {
            backup_points: None,
            backup_name: String::new(),
            update: None,
            backup_confirm: None,
            backup_busy: false,
            page_picker: None,
            active_page: SettingsPage::General,
            hover_drag: logic::HoverDragState::default(),
            startup_busy: false,
            hotkey_status: t("点击“修改”后按下新的组合键（如 Ctrl + Alt + Q）").to_string(),
            selected_hotkey_cat_id: None,
            selected_manage_cat_id: None,
            category_drag: None,
            capture_dialog: None,
            capture_target: None,
            modal: None,
            pending_confirm: None,
            notice: None,
            plugin_host: None,
            plugin_generation: 0,
            plugin_confirm: None,
            plugin_install_rx: None,
            plugin_busy: false,
            plugin_setting_bufs: HashMap::new(),
            plugin_saved_flash: None,
        }
    }
}

impl SettingsWindowState {
    pub(crate) fn open_page_picker(&mut self, category: &AppCategory) {
        self.selected_manage_cat_id = Some(category.id.clone());
        self.page_picker = Some(page_picker::Picker::new(category));
    }
    pub fn refresh_text_for_language(&mut self) {
        self.hotkey_status = t("点击“修改”后按下新的组合键（如 Ctrl + Alt + Q）").to_string();
    }

    pub fn open_global_hotkey_capture(&mut self, config: &LauncherConfig) {
        self.capture_target = Some(CaptureTarget::Global);
        self.capture_dialog = Some(HotkeyCaptureDialog::new(
            t("修改全局快捷键"),
            t("按下该组合键可随时呼出或隐藏启动台。"),
            config.hotkey_modifiers,
            config.hotkey_key,
        ));
    }

    pub fn open_plugin_hotkey_capture(&mut self, plugin_id: &str, name: &str, mods: i32, key: i32) {
        self.capture_target = Some(CaptureTarget::Plugin(plugin_id.to_string()));
        self.capture_dialog = Some(HotkeyCaptureDialog::new(
            t("设置插件快捷键"),
            format!("{name}\n{}", t("按下组合键后打开插件主界面。")),
            mods,
            key,
        ));
    }

    pub fn request_plugin_import(&mut self, path: PathBuf) {
        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        match host.inspect_package(&path) {
            Ok(inspected) => {
                let replaces = host.list().iter().any(|p| p.id() == inspected.id);
                self.plugin_confirm = Some(PluginImportConfirm {
                    path,
                    inspected,
                    replaces,
                });
            }
            Err(err) => {
                self.notice = Some((t("插件操作失败").to_string(), err.to_string()));
            }
        }
    }

    pub fn open_category_hotkey_capture(&mut self, cat: &AppCategory) {
        let desc = t("为分类“{0}”设置全局快捷键，按下后启动台打开并直接切换到该分类。")
            .replace("{0}", &cat.name);
        self.capture_target = Some(CaptureTarget::Category(cat.id.clone()));
        self.capture_dialog = Some(HotkeyCaptureDialog::new(
            t("设置分类快捷键"),
            desc,
            cat.hotkey_modifiers,
            cat.hotkey_key,
        ));
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        config: &mut LauncherConfig,
        config_path: &Path,
        system_dark: bool,
        win_key_held: bool,
    ) -> SettingsHostAction {
        let profile = lp_core::theme::resolve(config, None, system_dark);
        let style = ResolvedStyle::from_profile(&profile);
        let mut action = SettingsHostAction::None;
        let plugin_gen_before = self
            .plugin_host
            .as_ref()
            .map(|h| h.generation())
            .unwrap_or(0);

        let card_rect = ui.max_rect().shrink(1.0);
        let radius = CornerRadius::same(if style.is_frosted { 10 } else { 18 });
        ui.painter()
            .rect_filled(card_rect, radius, style.window_surface);
        ui.painter().rect_stroke(
            card_rect,
            radius,
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );

        let modal_open = self.update.is_some()
            || self.capture_dialog.is_some()
            || self.page_picker.is_some()
            || self.modal.is_some()
            || self.notice.is_some()
            || self.plugin_confirm.is_some()
            || self.plugin_busy;

        let sidebar_w = 192.0;
        let sidebar_rect = Rect::from_min_max(
            card_rect.min,
            Pos2::new(card_rect.left() + sidebar_w, card_rect.bottom()),
        );
        ui.painter().rect_filled(
            sidebar_rect,
            CornerRadius {
                nw: radius.nw,
                sw: radius.sw,
                ne: 0,
                se: 0,
            },
            style.sub_panel_bg,
        );
        ui.painter().line_segment(
            [
                Pos2::new(sidebar_rect.right(), sidebar_rect.top() + 1.0),
                Pos2::new(sidebar_rect.right(), sidebar_rect.bottom() - 1.0),
            ],
            Stroke::new(1.0, style.divider),
        );

        // Sidebar navigation
        let side_inner = sidebar_rect.shrink2(Vec2::new(18.0, 26.0));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(side_inner)
                .layout(Layout::top_down(egui::Align::Min)),
            |side| {
                let (title_rect, title_resp) = side.allocate_exact_size(
                    Vec2::new(side_inner.width(), 54.0),
                    if modal_open {
                        Sense::hover()
                    } else {
                        Sense::click_and_drag()
                    },
                );
                if !modal_open && title_resp.drag_started() {
                    action = SettingsHostAction::StartDragMove;
                }
                side.painter().text(
                    Pos2::new(title_rect.left() + 8.0, title_rect.top() + 2.0),
                    Align2::LEFT_TOP,
                    "LaunchPad",
                    FontId::proportional(20.0),
                    style.text_primary,
                );
                side.painter().text(
                    Pos2::new(title_rect.left() + 8.0, title_rect.top() + 30.0),
                    Align2::LEFT_TOP,
                    t("偏好设置"),
                    FontId::proportional(12.0),
                    style.text_secondary,
                );
                side.add_space(16.0);

                for page in SettingsPage::ALL {
                    let active = self.active_page == page;
                    let (btn_rect, resp) = side.allocate_exact_size(
                        Vec2::new(side_inner.width(), 36.0),
                        if modal_open {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Tab,
                            !modal_open,
                            active,
                            page.nav_label(),
                        )
                    });
                    if active {
                        side.painter().rect_filled(
                            btn_rect,
                            CornerRadius::same(10),
                            style.accent_light,
                        );
                    } else if resp.hovered() && !modal_open {
                        side.painter()
                            .rect_filled(btn_rect, CornerRadius::same(10), style.hover);
                    }
                    if resp.hovered() && !modal_open {
                        side.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    side.painter().text(
                        Pos2::new(btn_rect.left() + 14.0, btn_rect.center().y),
                        Align2::LEFT_CENTER,
                        page.nav_label(),
                        FontId::proportional(13.0),
                        if active {
                            style.text_primary
                        } else {
                            style.text_secondary
                        },
                    );
                    if resp.clicked() && !modal_open {
                        self.active_page = page;
                    }
                    side.add_space(4.0);
                }

                side.painter().text(
                    Pos2::new(side_inner.left() + 8.0, side_inner.bottom()),
                    Align2::LEFT_BOTTOM,
                    t("让常用工具触手可及"),
                    FontId::proportional(11.0),
                    style.text_hint,
                );
            },
        );

        // Right main area
        let right_outer = Rect::from_min_max(
            Pos2::new(sidebar_rect.right(), card_rect.top()),
            card_rect.max,
        )
        .shrink2(Vec2::new(28.0, 24.0));

        let header_h = 66.0;
        let footer_h = 48.0;
        let header_rect = Rect::from_min_max(
            right_outer.min,
            Pos2::new(right_outer.right(), right_outer.top() + header_h),
        );
        let body_outer = Rect::from_min_max(
            Pos2::new(right_outer.left(), header_rect.bottom() + 6.0),
            Pos2::new(right_outer.right(), right_outer.bottom() - footer_h - 14.0),
        );
        let footer_rect = Rect::from_min_max(
            Pos2::new(right_outer.left(), right_outer.bottom() - footer_h),
            right_outer.max,
        );

        // Header (draggable title strip + ✕ button)
        let hdr_drag = ui.interact(
            Rect::from_min_max(
                header_rect.min,
                Pos2::new(header_rect.right() - 40.0, header_rect.bottom()),
            ),
            ui.make_persistent_id("settings_header_drag"),
            if modal_open {
                Sense::hover()
            } else {
                Sense::click_and_drag()
            },
        );
        if !modal_open && hdr_drag.drag_started() {
            action = SettingsHostAction::StartDragMove;
        }
        let (title, subtitle) = self.active_page.heading();
        ui.painter().text(
            header_rect.min,
            Align2::LEFT_TOP,
            title,
            FontId::proportional(22.0),
            style.text_primary,
        );
        ui.painter().text(
            Pos2::new(header_rect.left(), header_rect.top() + 32.0),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(12.0),
            style.text_secondary,
        );

        let close_rect = Rect::from_min_size(
            Pos2::new(header_rect.right() - 34.0, header_rect.top()),
            Vec2::splat(34.0),
        );
        let close_resp = ui.interact(
            close_rect,
            ui.make_persistent_id("settings_close_x"),
            if modal_open {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        close_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, !modal_open, t("保存并关闭"))
        });
        if close_resp.hovered() && !modal_open {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(10), style.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            "✕",
            FontId::proportional(14.0),
            style.text_secondary,
        );
        if close_resp.clicked() && !modal_open {
            action = SettingsHostAction::DoneAndClose;
        }

        // Scrollable card body
        let body_fill = if style.is_frosted {
            with_alpha(style.panel_bg, 200)
        } else {
            style.panel_bg
        };
        ui.painter()
            .rect_filled(body_outer, CornerRadius::same(16), body_fill);
        ui.painter().rect_stroke(
            body_outer,
            CornerRadius::same(16),
            Stroke::new(1.0, style.divider),
            StrokeKind::Inside,
        );
        let body_inner = body_outer.shrink2(Vec2::new(22.0, 18.0));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body_inner)
                .layout(Layout::top_down(egui::Align::Min)),
            |body| {
                body.add_enabled_ui(!modal_open, |body| {
                    egui::ScrollArea::vertical()
                        .id_salt(format!("settings_page_{:?}", self.active_page))
                        .auto_shrink([false, false])
                        .show(body, |scroll| {
                            scroll.set_min_width(body_inner.width());
                            match self.active_page {
                                SettingsPage::General => {
                                    render_general_page(scroll, self, config, &style, &mut action)
                                }
                                SettingsPage::Hotkey => {
                                    render_hotkey_page(scroll, self, config, &style, &mut action)
                                }
                                SettingsPage::Appearance => render_appearance_page(
                                    scroll,
                                    self,
                                    config,
                                    system_dark,
                                    &style,
                                    &mut action,
                                ),
                                SettingsPage::Manage => {
                                    render_manage_page(scroll, self, config, &style, &mut action)
                                }
                                SettingsPage::Backup => {
                                    render_backup_page(scroll, self, config, &style, &mut action)
                                }
                                SettingsPage::Plugins => render_plugins_page(scroll, self, &style),
                                SettingsPage::About => {
                                    render_about_page(scroll, config_path, &style, &mut action)
                                }
                            }
                        });
                });
            },
        );

        // Bottom bar ("设置会自动保存" + "完成")
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(footer_rect)
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ftr| {
                ftr.label(
                    egui::RichText::new(t("设置会自动保存"))
                        .font(FontId::proportional(11.0))
                        .color(style.text_hint),
                );
                ftr.with_layout(Layout::right_to_left(egui::Align::Center), |r| {
                    let done = action_button(
                        r,
                        "settings_done_btn",
                        t("完成"),
                        Vec2::new(96.0, 40.0),
                        !modal_open,
                        true,
                        &style,
                    );
                    if done.clicked() && !modal_open {
                        action = SettingsHostAction::DoneAndClose;
                    }
                });
            },
        );

        // Overlay dialogs (Hotkey Capture / Confirm or Prompt / Notice)
        if self.page_picker.is_some() {
            page_picker::render(ui, card_rect, self, config, &style, &mut action);
        } else if let Some(mut dialog) = self.capture_dialog.take() {
            if let Some(outcome) = dialog.render(ui, card_rect, &style, win_key_held) {
                let target = self.capture_target.take();
                match outcome {
                    HotkeyCaptureOutcome::Cancelled => {
                        action = SettingsHostAction::ReRegisterHotkeys;
                    }
                    HotkeyCaptureOutcome::Accepted { mods, key } => match target {
                        Some(CaptureTarget::Global) => {
                            if let Err(err) = validate_global_hotkey(config, mods, key) {
                                self.notice = Some((
                                    if mods == 0 && key == 0 {
                                        t("无法清除").to_string()
                                    } else {
                                        t("快捷键冲突").to_string()
                                    },
                                    err,
                                ));
                                action = SettingsHostAction::ReRegisterHotkeys;
                            } else {
                                let prev_mods = config.hotkey_modifiers;
                                let prev_key = config.hotkey_key;
                                config.hotkey_modifiers = mods;
                                config.hotkey_key = key;
                                self.hotkey_status = t("快捷键已修改并立即生效。").to_string();
                                action = SettingsHostAction::CommitGlobalHotkey {
                                    prev_mods,
                                    prev_key,
                                };
                            }
                        }
                        Some(CaptureTarget::Category(cat_id)) => {
                            if let Err(err) = validate_category_hotkey(config, &cat_id, mods, key) {
                                self.notice = Some((t("快捷键冲突").to_string(), err));
                                action = SettingsHostAction::ReRegisterHotkeys;
                            } else if let Some(cat) =
                                config.categories.iter_mut().find(|c| c.id == cat_id)
                            {
                                let prev_mods = cat.hotkey_modifiers;
                                let prev_key = cat.hotkey_key;
                                cat.hotkey_modifiers = mods;
                                cat.hotkey_key = key;
                                action = SettingsHostAction::CommitCategoryHotkey {
                                    category_id: cat_id,
                                    prev_mods,
                                    prev_key,
                                };
                            } else {
                                action = SettingsHostAction::ReRegisterHotkeys;
                            }
                        }
                        Some(CaptureTarget::Plugin(plugin_id)) => {
                            if key != 0 {
                                match validate_plugin_hotkey(
                                    config,
                                    self.plugin_host.as_deref(),
                                    &plugin_id,
                                    mods,
                                    key,
                                ) {
                                    Ok(()) => {
                                        if let Some(host) = self.plugin_host.clone() {
                                            match host.set_hotkey(&plugin_id, mods, key) {
                                                Ok(()) => {
                                                    self.plugin_generation = host.generation();
                                                    action = SettingsHostAction::ReRegisterHotkeys;
                                                }
                                                Err(err) => {
                                                    self.notice = Some((
                                                        t("插件操作失败").to_string(),
                                                        err.to_string(),
                                                    ));
                                                    action = SettingsHostAction::ReRegisterHotkeys;
                                                }
                                            }
                                        } else {
                                            action = SettingsHostAction::ReRegisterHotkeys;
                                        }
                                    }
                                    Err(msg) => {
                                        self.notice = Some((t("快捷键冲突").to_string(), msg));
                                        action = SettingsHostAction::ReRegisterHotkeys;
                                    }
                                }
                            } else if let Some(host) = self.plugin_host.clone() {
                                if let Err(err) = host.set_hotkey(&plugin_id, 0, 0) {
                                    self.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                                self.plugin_generation = host.generation();
                                action = SettingsHostAction::ReRegisterHotkeys;
                            } else {
                                action = SettingsHostAction::ReRegisterHotkeys;
                            }
                        }
                        None => action = SettingsHostAction::ReRegisterHotkeys,
                    },
                }
            } else {
                self.capture_dialog = Some(dialog);
            }
        } else if self.modal.is_some() {
            if let Some(outcome) = render_modal_dialog(ui, card_rect, &mut self.modal, &style, 1.0)
            {
                let pending = self.pending_confirm.take();
                match (outcome, pending) {
                    (
                        DialogOutcome::PromptConfirmed {
                            kind: PromptKind::RenameCategory { category_id },
                            value,
                        },
                        _,
                    ) => match rename_category(config, &category_id, &value) {
                        Ok(()) => action = SettingsHostAction::RefreshMainWindow,
                        Err(msg) => {
                            self.notice = Some((t("分类名称重复").to_string(), msg));
                        }
                    },
                    (
                        DialogOutcome::Confirmed(_),
                        Some(SettingsConfirmKind::DeleteCategory(cat_id)),
                    ) => {
                        if delete_category_preserve_files(config, &cat_id) {
                            if self.selected_manage_cat_id.as_deref() == Some(cat_id.as_str()) {
                                self.selected_manage_cat_id = None;
                            }
                            if self.selected_hotkey_cat_id.as_deref() == Some(cat_id.as_str()) {
                                self.selected_hotkey_cat_id = None;
                            }
                            action = SettingsHostAction::RefreshMainWindow;
                        }
                    }
                    (DialogOutcome::Confirmed(_), Some(SettingsConfirmKind::ClearAll)) => {
                        clear_all_entries_preserve_files(config);
                        action = SettingsHostAction::RefreshMainWindow;
                    }
                    (DialogOutcome::Confirmed(_), Some(SettingsConfirmKind::FactoryReset)) => {
                        action = SettingsHostAction::FactoryReset;
                    }
                    (
                        DialogOutcome::Confirmed(_),
                        Some(SettingsConfirmKind::EnablePlugin(plugin_id)),
                    ) => {
                        if let Some(host) = self.plugin_host.clone() {
                            match host.set_enabled(&plugin_id, true) {
                                Ok(()) => {
                                    self.plugin_generation = host.generation();
                                    action = SettingsHostAction::ReRegisterHotkeys;
                                }
                                Err(err) => {
                                    self.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                            }
                        }
                    }
                    (
                        DialogOutcome::Confirmed(_),
                        Some(SettingsConfirmKind::UninstallPlugin(plugin_id)),
                    ) => {
                        if let Some(host) = self.plugin_host.clone() {
                            match host.uninstall(&plugin_id) {
                                Ok(()) => {
                                    self.plugin_generation = host.generation();
                                    action = SettingsHostAction::ReRegisterHotkeys;
                                }
                                Err(err) => {
                                    self.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some((version, notes, status, busy)) = &self.update {
            egui::Modal::new(egui::Id::unique("software-update")).show(ui.ctx(), |panel| {
                panel.set_width(440.);
                panel.heading(format!("{}  {version}", t("软件更新")));
                egui::ScrollArea::vertical()
                    .max_height(260.)
                    .show(panel, |body| {
                        for line in notes.lines().take(120) {
                            if line.starts_with('#') {
                                body.strong(line.trim_start_matches('#').trim());
                            } else {
                                body.label(line.trim_start_matches("- ").replace("**", ""));
                            }
                        }
                    });
                if *busy {
                    panel.spinner();
                }
                panel.label(status);
                panel.horizontal_wrapped(|row| {
                    if *busy {
                        if row.button(t("取消")).clicked() {
                            action = SettingsHostAction::CancelUpdate;
                        }
                    } else {
                        if !version.is_empty() {
                            if row.button(t("立即更新")).clicked() {
                                action = SettingsHostAction::DownloadUpdate;
                            }
                            if row.button(t("忽略此版本")).clicked() {
                                action = SettingsHostAction::IgnoreVersion(version.clone());
                            }
                        }
                        if row.button(t("下次再说")).clicked() {
                            action = SettingsHostAction::Later;
                        }
                        row.hyperlink_to(
                            t("手动下载"),
                            "https://github.com/lokey-t/launchPad/releases",
                        );
                    }
                });
            });
        } else if let Some((title, msg)) = self.notice.take() {
            self.modal = Some(ModalDialog::notify(title, msg));
        }

        if self.plugin_confirm.is_some() {
            render_plugin_import_confirm(ui, card_rect, self, &style);
        }
        if action == SettingsHostAction::None
            && self
                .plugin_host
                .as_ref()
                .is_some_and(|h| h.generation() != plugin_gen_before)
        {
            action = SettingsHostAction::ReRegisterHotkeys;
        }

        action
    }
}

fn validate_plugin_hotkey(
    config: &LauncherConfig,
    host: Option<&PluginHost>,
    plugin_id: &str,
    mods: i32,
    key: i32,
) -> Result<(), String> {
    if (config.hotkey_modifiers == mods && config.hotkey_key == key)
        || config
            .categories
            .iter()
            .any(|c| c.hotkey_modifiers == mods && c.hotkey_key == key)
    {
        return Err(t("该组合键已被主界面或分类占用，请换一个。").to_string());
    }
    if let Some(host) = host
        && let Some(conflict) = host.list().into_iter().find(|p| {
            p.id() != plugin_id
                && p.v2().is_some_and(|m| m.supports_hotkey)
                && p.state.hotkey_modifiers == mods
                && p.state.hotkey_key == key
        })
    {
        return Err(t("该组合键已被插件“{0}”占用，请换一个。").replace("{0}", conflict.name()));
    }
    if let Ok(probe) = lp_platform::hotkey::HotkeyService::start() {
        let ok = probe.register(0x4FFF, mods, key);
        probe.unregister(0x4FFF);
        if !ok {
            return Err(t("快捷键已被占用，请修改组合键。").to_string());
        }
    }
    Ok(())
}
