use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::LauncherConfig;
use lp_core::i18n::t;

use crate::ui::style::ResolvedStyle;

pub const TRAY_MENU_WIDTH_DIP: f32 = 172.0;
pub const TRAY_MENU_HEIGHT_DIP: f32 = 132.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMenuAction {
    None,
    ShowMain,
    OpenSettings,
    ExitApp,
    Dismiss,
}

#[derive(Debug, Default)]
pub struct TrayMenuState {
    pub highlighted: Option<usize>,
}

impl TrayMenuState {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        config: &LauncherConfig,
        system_dark: bool,
    ) -> TrayMenuAction {
        let profile = lp_core::theme::resolve(config, None, system_dark);
        let style = ResolvedStyle::from_profile(&profile);

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return TrayMenuAction::Dismiss;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            self.highlighted = Some(match self.highlighted {
                Some(i) => (i + 1) % 3,
                None => 0,
            });
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            self.highlighted = Some(match self.highlighted {
                Some(0) | None => 2,
                Some(i) => i - 1,
            });
        }
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            return match self.highlighted.unwrap_or(0) {
                0 => TrayMenuAction::ShowMain,
                1 => TrayMenuAction::OpenSettings,
                _ => TrayMenuAction::ExitApp,
            };
        }

        let card_rect = ui.max_rect().shrink(1.0);
        let radius = CornerRadius::same(if style.is_frosted { 8 } else { 12 });
        let bg = if style.is_frosted {
            style.window_surface
        } else {
            style.popup_surface
        };
        ui.painter().rect_filled(card_rect, radius, bg);
        ui.painter().rect_stroke(
            card_rect,
            radius,
            Stroke::new(1.0, style.popup_border),
            StrokeKind::Inside,
        );

        let items = [
            ("▦", t("显示主界面"), TrayMenuAction::ShowMain, false),
            ("⚙", t("设置"), TrayMenuAction::OpenSettings, true),
            ("⏻", t("退出"), TrayMenuAction::ExitApp, false),
        ];

        let mut action = TrayMenuAction::None;
        let pad_x = 6.0;
        let mut y = card_rect.top() + 8.0;
        let row_h = 34.0;
        let row_w = (card_rect.width() - pad_x * 2.0).max(40.0);

        for (idx, (icon, label, cmd, sep_after)) in items.iter().enumerate() {
            let row_rect = Rect::from_min_size(
                Pos2::new(card_rect.left() + pad_x, y),
                Vec2::new(row_w, row_h),
            );
            let resp = ui.interact(
                row_rect,
                ui.make_persistent_id(format!("tray_menu_item_{idx}")),
                Sense::click(),
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *label));
            if resp.hovered() {
                self.highlighted = Some(idx);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if self.highlighted == Some(idx) {
                ui.painter()
                    .rect_filled(row_rect, CornerRadius::same(7), style.popup_hover);
            }
            ui.painter().text(
                Pos2::new(row_rect.left() + 12.0, row_rect.center().y),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(13.0),
                style.text_secondary,
            );
            ui.painter().text(
                Pos2::new(row_rect.left() + 32.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.0),
                style.popup_text,
            );
            if resp.clicked() {
                action = *cmd;
            }
            y += row_h + 2.0;

            if *sep_after {
                let div_y = y + 3.0;
                ui.painter().line_segment(
                    [
                        Pos2::new(card_rect.left() + 12.0, div_y),
                        Pos2::new(card_rect.right() - 12.0, div_y),
                    ],
                    Stroke::new(1.0, style.divider),
                );
                y += 8.0;
            }
        }

        action
    }
}
