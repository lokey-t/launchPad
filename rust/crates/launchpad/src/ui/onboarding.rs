use egui::{
    Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use lp_core::config::{LauncherConfig, format_hotkey};

use crate::ui::hotkey_dialog::{HotkeyCaptureDialog, HotkeyCaptureOutcome};
use crate::ui::settings::logic::validate_global_hotkey;
use crate::ui::style::{ResolvedStyle, with_opacity};

pub const ONBOARDING_WIDTH_DIP: f32 = 620.0;
pub const ONBOARDING_HEIGHT_DIP: f32 = 570.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardingHostAction {
    None,
    CompletedApplyDraft,
    UseDefaultsOrCancel,
    StartDragMove,
    SuspendHotkeys,
    ResumeHotkeys,
}

pub struct OnboardingWindowState {
    pub draft: LauncherConfig,
    pub step: usize,
    pub revisit: bool,
    pub capture_dialog: Option<HotkeyCaptureDialog>,
    pub finish_error: Option<String>,
}

impl OnboardingWindowState {
    pub fn new(current: &LauncherConfig, revisit: bool) -> Self {
        Self {
            draft: current.clone(),
            step: 0,
            revisit,
            capture_dialog: None,
            finish_error: None,
        }
    }

    fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.draft.language == "en-US" {
            en
        } else {
            zh
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        system_dark: bool,
        win_key_held: bool,
    ) -> OnboardingHostAction {
        let profile = lp_core::theme::resolve(&self.draft, None, system_dark);
        let style = ResolvedStyle::from_profile(&profile);
        let mut action = OnboardingHostAction::None;

        let card_rect = ui.max_rect().shrink(1.0);
        let radius = CornerRadius::same(if style.is_frosted { 12 } else { 20 });
        ui.painter()
            .rect_filled(card_rect, radius, style.window_surface);
        ui.painter().rect_stroke(
            card_rect,
            radius,
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );

        let inner = card_rect.shrink(34.0);
        let modal_open = self.capture_dialog.is_some();

        let (title, description) = match self.step {
            0 => (
                self.tr("欢迎使用 LaunchPad", "Welcome to LaunchPad"),
                self.tr(
                    "只需几步，选择适合你的语言和操作方式。所有选项之后都可以在设置中修改。",
                    "Choose your language and everyday preferences. You can change everything later in Settings.",
                ),
            ),
            1 => (
                self.tr("按你的习惯运行", "Fit your everyday routine"),
                self.tr(
                    "选择启动与添加应用的方式。",
                    "Choose how LaunchPad starts and imports apps.",
                ),
            ),
            _ => (
                self.tr("最后，选一个喜欢的外观", "One last thing: your look"),
                self.tr(
                    "先从基础外观开始。更多配色、磨砂与背景，可在主题中心调整。",
                    "Start with a simple look. Explore colors, glass and backgrounds in the theme center later.",
                ),
            ),
        };

        let progress_prefix = self.tr("初次见面，设置你的启动台", "Make LaunchPad yours");
        let progress_text = format!("{progress_prefix}   {} / 3", self.step + 1);

        let header_h = 112.0;
        let footer_h = 44.0;
        let header_rect =
            Rect::from_min_max(inner.min, Pos2::new(inner.right(), inner.top() + header_h));
        let body_rect = Rect::from_min_max(
            Pos2::new(inner.left(), header_rect.bottom() + 14.0),
            Pos2::new(inner.right(), inner.bottom() - footer_h - 14.0),
        );
        let footer_rect = Rect::from_min_max(
            Pos2::new(inner.left(), inner.bottom() - footer_h),
            inner.max,
        );

        let hdr_drag = ui.interact(
            header_rect,
            ui.make_persistent_id("onboarding_header_drag"),
            if modal_open {
                Sense::hover()
            } else {
                Sense::click_and_drag()
            },
        );
        if !modal_open && hdr_drag.drag_started() {
            action = OnboardingHostAction::StartDragMove;
        }

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header_rect)
                .layout(Layout::top_down(egui::Align::Min)),
            |hdr| {
                hdr.label(
                    egui::RichText::new(progress_text)
                        .font(FontId::proportional(12.0))
                        .color(style.accent_deep),
                );
                hdr.add_space(10.0);
                hdr.label(
                    egui::RichText::new(title)
                        .font(FontId::proportional(26.0))
                        .strong()
                        .color(style.text_primary),
                );
                hdr.add_space(8.0);
                hdr.label(
                    egui::RichText::new(description)
                        .font(FontId::proportional(13.0))
                        .color(style.text_secondary),
                );
            },
        );

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .layout(Layout::top_down(egui::Align::Min)),
            |body| {
                body.add_enabled_ui(!modal_open, |body| {
                    egui::ScrollArea::vertical()
                        .id_salt("onboarding_body_scroll")
                        .auto_shrink([false, false])
                        .show(body, |scroll| {
                            scroll.set_min_width(body_rect.width());
                            match self.step {
                                0 => self.render_step_one(scroll, &style, &mut action),
                                1 => self.render_step_two(scroll, &style),
                                _ => self.render_step_three(scroll, &style),
                            }
                            if let Some(err) = &self.finish_error {
                                scroll.add_space(10.0);
                                scroll.label(
                                    egui::RichText::new(err)
                                        .font(FontId::proportional(12.0))
                                        .color(Color32::from_rgb(200, 60, 60)),
                                );
                            }
                        });
                });
            },
        );

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(footer_rect)
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ftr| {
                let skip_label = if self.revisit {
                    self.tr("取消", "Cancel")
                } else {
                    self.tr("使用默认设置", "Use defaults")
                };
                if draw_onboarding_btn(ftr, "ob_skip_btn", skip_label, false, !modal_open, &style)
                    .clicked()
                    && !modal_open
                {
                    action = OnboardingHostAction::UseDefaultsOrCancel;
                }

                ftr.with_layout(Layout::right_to_left(egui::Align::Center), |r| {
                    let next_label = if self.step == 2 {
                        self.tr("完成并开始", "Finish & start")
                    } else {
                        self.tr("下一步", "Next")
                    };
                    if draw_onboarding_btn(r, "ob_next_btn", next_label, true, !modal_open, &style)
                        .clicked()
                        && !modal_open
                    {
                        if self.step < 2 {
                            self.step += 1;
                        } else {
                            self.draft.onboarding_pending = false;
                            action = OnboardingHostAction::CompletedApplyDraft;
                        }
                    }

                    if self.step > 0 {
                        r.add_space(8.0);
                        let back_label = self.tr("上一步", "Back");
                        if draw_onboarding_btn(
                            r,
                            "ob_back_btn",
                            back_label,
                            false,
                            !modal_open,
                            &style,
                        )
                        .clicked()
                            && !modal_open
                        {
                            self.step = self.step.saturating_sub(1);
                        }
                    }
                });
            },
        );

        if let Some(mut dialog) = self.capture_dialog.take() {
            if let Some(outcome) = dialog.render(ui, card_rect, &style, win_key_held) {
                if let HotkeyCaptureOutcome::Accepted { mods, key } = outcome
                    && mods != 0
                    && key != 0
                    && validate_global_hotkey(&self.draft, mods, key).is_ok()
                {
                    self.draft.hotkey_modifiers = mods;
                    self.draft.hotkey_key = key;
                }
                action = OnboardingHostAction::ResumeHotkeys;
            } else {
                self.capture_dialog = Some(dialog);
            }
        }

        action
    }

    fn render_step_one(
        &mut self,
        ui: &mut egui::Ui,
        style: &ResolvedStyle,
        action: &mut OnboardingHostAction,
    ) {
        ui.label(
            egui::RichText::new(self.tr("界面语言", "Language"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        ui.add_space(8.0);
        if let Some(lang) = onboarding_choice(
            ui,
            "ob_lang",
            &[("zh-CN", "简体中文"), ("en-US", "English")],
            &self.draft.language,
            style,
        ) {
            self.draft.language = lang;
        }

        ui.add_space(18.0);
        let hk = format_hotkey(self.draft.hotkey_modifiers, self.draft.hotkey_key);
        let hint = if self.draft.language == "en-US" {
            format!("Press {hk} to show or hide LaunchPad.")
        } else {
            format!("按 {hk}，即可呼出或隐藏启动台。")
        };
        ui.label(
            egui::RichText::new(hint)
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        ui.add_space(10.0);
        let btn_text = self.tr("自定义呼出快捷键…", "Customize activation shortcut…");
        if draw_onboarding_btn(ui, "ob_shortcut_btn", btn_text, false, true, style).clicked() {
            self.capture_dialog = Some(HotkeyCaptureDialog::new(
                self.tr("呼出快捷键", "Activation shortcut"),
                self.tr(
                    "按下你习惯的组合键。",
                    "Press your preferred key combination.",
                ),
                self.draft.hotkey_modifiers,
                self.draft.hotkey_key,
            ));
            *action = OnboardingHostAction::SuspendHotkeys;
        }
    }

    fn render_step_two(&mut self, ui: &mut egui::Ui, style: &ResolvedStyle) {
        onboarding_checkbox(
            ui,
            "ob_autostart",
            self.tr(
                "登录 Windows 时自动启动",
                "Launch when signing in to Windows",
            ),
            &mut self.draft.auto_start,
            style,
        );
        ui.add_space(12.0);
        onboarding_checkbox(
            ui,
            "ob_minimize",
            self.tr("开机自启时最小化", "Start minimized at sign-in"),
            &mut self.draft.minimize_to_tray,
            style,
        );
        ui.add_space(18.0);
        ui.label(
            egui::RichText::new(self.tr("打开应用的方式", "Launch apps with"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        ui.add_space(8.0);
        let single = self.tr("单击", "Single click");
        let double = self.tr("双击", "Double click");
        if let Some(mode) = onboarding_choice(
            ui,
            "ob_launch_mode",
            &[("Single", single), ("Double", double)],
            &self.draft.launch_mode,
            style,
        ) {
            self.draft.launch_mode = mode;
        }
    }

    fn render_step_three(&mut self, ui: &mut egui::Ui, style: &ResolvedStyle) {
        ui.label(
            egui::RichText::new(self.tr("外观", "Appearance"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        ui.add_space(8.0);
        let light = self.tr("浅色", "Light");
        let dark = self.tr("深色", "Dark");
        let sys = self.tr("跟随系统", "System");
        if let Some(theme) = onboarding_choice(
            ui,
            "ob_theme",
            &[("Light", light), ("Dark", dark), ("System", sys)],
            &self.draft.theme,
            style,
        ) {
            self.draft.theme = theme;
        }
        ui.add_space(18.0);
        let guide = self.tr(
            "开始使用：\n① 把应用、文件或快捷方式拖入主页。\n② 点击 ＋ 创建分类，拖动图标整理位置。\n③ 关闭窗口后，仍可用快捷键再次打开。",
            "Get started:\n1. Drop apps, files or shortcuts onto home.\n2. Click + to create categories and drag icons to organize.\n3. Use your shortcut to bring LaunchPad back anytime.",
        );
        ui.label(
            egui::RichText::new(guide)
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
    }
}

fn onboarding_choice(
    ui: &mut egui::Ui,
    id_prefix: &str,
    items: &[(&str, &str)],
    current: &str,
    style: &ResolvedStyle,
) -> Option<String> {
    let mut picked = None;
    ui.horizontal(|row| {
        row.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        for (val, label) in items {
            let active = *val == current;
            let text_w = row
                .painter()
                .layout_no_wrap(
                    (*label).to_string(),
                    FontId::proportional(13.0),
                    style.text_primary,
                )
                .size()
                .x;
            let (rect, resp) =
                row.allocate_exact_size(Vec2::new((text_w + 30.0).max(86.0), 36.0), Sense::click());
            let _ = row.make_persistent_id(format!("{id_prefix}_{val}"));
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *label)
            });
            let bg = if active {
                style.accent_light
            } else if resp.hovered() {
                style.hover
            } else {
                style.sub_panel_bg
            };
            let border = if active {
                style.accent_deep
            } else {
                style.border
            };
            let fg = if active {
                style.accent_deep
            } else {
                style.text_primary
            };
            row.painter().rect_filled(rect, CornerRadius::same(10), bg);
            row.painter().rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            if resp.hovered() {
                row.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            row.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.0),
                fg,
            );
            if resp.clicked() {
                picked = Some((*val).to_string());
            }
        }
    });
    picked
}

fn onboarding_checkbox(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut bool,
    style: &ResolvedStyle,
) {
    let (row_rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    let box_rect = Rect::from_min_size(
        Pos2::new(row_rect.left(), row_rect.center().y - 9.0),
        Vec2::splat(18.0),
    );
    ui.painter().rect_filled(
        box_rect,
        CornerRadius::same(5),
        if *value {
            style.accent_deep
        } else {
            style.sub_panel_bg
        },
    );
    ui.painter().rect_stroke(
        box_rect,
        CornerRadius::same(5),
        Stroke::new(
            1.0,
            if *value {
                style.accent_deep
            } else {
                style.border
            },
        ),
        StrokeKind::Inside,
    );
    if *value {
        ui.painter().text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            "✓",
            FontId::proportional(12.0),
            style.tab_active_text,
        );
    }
    ui.painter().text(
        Pos2::new(box_rect.right() + 10.0, row_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        style.text_primary,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *value = !*value;
    }
}

fn draw_onboarding_btn(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    style: &ResolvedStyle,
) -> egui::Response {
    let text_w = ui
        .painter()
        .layout_no_wrap(
            label.to_string(),
            FontId::proportional(13.0),
            style.text_primary,
        )
        .size()
        .x;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new((text_w + 34.0).max(88.0), 38.0), sense);
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let alpha = if !enabled {
        0.45
    } else if resp.hovered() {
        0.84
    } else {
        1.0
    };
    let bg = if primary {
        with_opacity(style.tab_active_bg, alpha)
    } else if resp.hovered() && enabled {
        style.hover
    } else {
        with_opacity(style.sub_panel_bg, alpha)
    };
    let fg = if primary {
        with_opacity(style.tab_active_text, alpha)
    } else {
        with_opacity(style.text_primary, alpha)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    if !primary {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, with_opacity(style.border, alpha)),
            StrokeKind::Inside,
        );
    }
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        fg,
    );
    resp
}
