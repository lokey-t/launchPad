use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use lp_core::config::format_hotkey;
use lp_core::i18n::t;

use crate::ui::settings::logic::{egui_key_to_vk, egui_modifiers_to_win32, is_modifier_key};
use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone)]
pub struct HotkeyCaptureDialog {
    pub title: String,
    pub description: String,
    pub captured_mods: i32,
    pub captured_key: i32,
    pub has_capture: bool,
    pub status_text: String,
    pub initial_focus_pending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyCaptureOutcome {
    Accepted { mods: i32, key: i32 },
    Cancelled,
}

impl HotkeyCaptureDialog {
    pub fn new(
        title: impl Into<String>,
        description: impl Into<String>,
        current_mods: i32,
        current_key: i32,
    ) -> Self {
        let has_capture = current_mods != 0 && current_key != 0;
        let status_text = if has_capture {
            t("已捕获当前快捷键，可重新按下更换，或点击“确定”保存。").to_string()
        } else {
            t("正在监听按键，请按下组合键（需包含 Ctrl / Alt / Shift / Win 之一），按 Esc 取消。")
                .to_string()
        };
        Self {
            title: title.into(),
            description: description.into(),
            captured_mods: current_mods,
            captured_key: current_key,
            has_capture,
            status_text,
            initial_focus_pending: true,
        }
    }

    pub fn set_captured(&mut self, mods: i32, key: i32) {
        self.captured_mods = mods;
        self.captured_key = key;
        self.has_capture = mods != 0 && key != 0;
        self.status_text = t("已捕获，可重新按下更换，或点击“确定”保存。").to_string();
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        window_rect: Rect,
        style: &ResolvedStyle,
        win_key_held: bool,
    ) -> Option<HotkeyCaptureOutcome> {
        let backdrop_resp = ui.interact(
            window_rect,
            ui.make_persistent_id("hotkey_capture_backdrop"),
            Sense::click(),
        );
        backdrop_resp.widget_info(|| egui::WidgetInfo::new(egui::Role::Pane));
        ui.painter().rect_filled(
            window_rect.shrink(1.0),
            CornerRadius::same(16),
            with_opacity(Color32::from_rgba_unmultiplied(0, 0, 0, 95), 1.0),
        );

        let mut esc_pressed = false;
        let mut enter_pressed = false;
        let mut captured_event: Option<(i32, i32)> = None;
        let mut missing_mod = false;
        ui.input(|i| {
            let mods_w32 = egui_modifiers_to_win32(i.modifiers, win_key_held);
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } = ev
                {
                    if *key == egui::Key::Escape {
                        esc_pressed = true;
                        break;
                    }
                    if *key == egui::Key::Enter && mods_w32 == 0 && self.has_capture {
                        enter_pressed = true;
                        break;
                    }
                    if is_modifier_key(*key) {
                        continue;
                    }
                    if mods_w32 == 0 {
                        missing_mod = true;
                        continue;
                    }
                    if let Some(vk) = egui_key_to_vk(*key) {
                        captured_event = Some((mods_w32, vk));
                    }
                }
            }
        });

        if esc_pressed {
            return Some(HotkeyCaptureOutcome::Cancelled);
        }
        if enter_pressed && self.has_capture {
            return Some(HotkeyCaptureOutcome::Accepted {
                mods: self.captured_mods,
                key: self.captured_key,
            });
        }
        if let Some((m, vk)) = captured_event {
            self.set_captured(m, vk);
        } else if missing_mod {
            self.status_text = t("请至少包含一个修饰键（Ctrl / Alt / Shift / Win）。").to_string();
        }

        let card_w = 420.0f32.min((window_rect.width() - 40.0).max(300.0));
        let card_h = 280.0f32;
        let card_rect = Rect::from_center_size(window_rect.center(), Vec2::new(card_w, card_h));

        ui.painter()
            .rect_filled(card_rect, CornerRadius::same(20), style.panel_bg);
        ui.painter().rect_stroke(
            card_rect,
            CornerRadius::same(20),
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );

        let inner = card_rect.shrink(26.0);
        let mut outcome: Option<HotkeyCaptureOutcome> = None;

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
            |card| {
                card.horizontal(|hdr| {
                    hdr.label(
                        egui::RichText::new(&self.title)
                            .font(FontId::proportional(20.0))
                            .strong()
                            .color(style.text_primary),
                    );
                    hdr.with_layout(Layout::right_to_left(Align::Center), |r| {
                        let (x_rect, x_resp) =
                            r.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        if x_resp.hovered() {
                            r.painter()
                                .rect_filled(x_rect, CornerRadius::same(8), style.hover);
                            r.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        r.painter().text(
                            x_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "✕",
                            FontId::proportional(13.0),
                            style.text_secondary,
                        );
                        if x_resp.clicked() {
                            outcome = Some(HotkeyCaptureOutcome::Cancelled);
                        }
                    });
                });

                card.add_space(6.0);
                card.label(
                    egui::RichText::new(&self.description)
                        .font(FontId::proportional(12.0))
                        .color(style.text_secondary),
                );

                card.add_space(16.0);
                let (box_rect, _) =
                    card.allocate_exact_size(Vec2::new(inner.width(), 58.0), Sense::hover());
                card.painter()
                    .rect_filled(box_rect, CornerRadius::same(12), style.search_bg);
                card.painter().rect_stroke(
                    box_rect,
                    CornerRadius::same(12),
                    Stroke::new(
                        1.0,
                        if self.has_capture {
                            style.accent_deep
                        } else {
                            style.border
                        },
                    ),
                    StrokeKind::Inside,
                );
                let display_text = if self.has_capture {
                    format_hotkey(self.captured_mods, self.captured_key)
                } else {
                    t("请按下组合键…").to_string()
                };
                card.painter().text(
                    box_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    display_text,
                    FontId::proportional(20.0),
                    if self.has_capture {
                        style.accent_deep
                    } else {
                        style.text_hint
                    },
                );

                card.add_space(10.0);
                card.label(
                    egui::RichText::new(&self.status_text)
                        .font(FontId::proportional(11.0))
                        .color(style.text_hint),
                );

                let btn_y = inner.bottom() - 38.0;
                let btn_row = Rect::from_min_max(
                    Pos2::new(inner.left(), btn_y),
                    Pos2::new(inner.right(), inner.bottom()),
                );
                card.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(btn_row)
                        .layout(Layout::right_to_left(Align::Center)),
                    |btns| {
                        let ok_rect = draw_dialog_btn(
                            btns,
                            "hotkey_ok_btn",
                            t("确定"),
                            Vec2::new(96.0, 38.0),
                            true,
                            self.has_capture,
                            style,
                        );
                        if ok_rect.clicked() && self.has_capture {
                            outcome = Some(HotkeyCaptureOutcome::Accepted {
                                mods: self.captured_mods,
                                key: self.captured_key,
                            });
                        }
                        btns.add_space(10.0);
                        let clear_resp = draw_dialog_btn(
                            btns,
                            "hotkey_clear_btn",
                            t("清除"),
                            Vec2::new(82.0, 38.0),
                            false,
                            self.has_capture,
                            style,
                        );
                        if clear_resp.clicked() && self.has_capture {
                            self.captured_mods = 0;
                            self.captured_key = 0;
                            self.has_capture = false;
                            outcome = Some(HotkeyCaptureOutcome::Accepted { mods: 0, key: 0 });
                        }
                        btns.add_space(10.0);
                        let cancel_resp = draw_dialog_btn(
                            btns,
                            "hotkey_cancel_btn",
                            t("取消"),
                            Vec2::new(82.0, 38.0),
                            false,
                            true,
                            style,
                        );
                        if cancel_resp.clicked() {
                            outcome = Some(HotkeyCaptureOutcome::Cancelled);
                        }
                    },
                );
            },
        );

        self.initial_focus_pending = false;
        outcome
    }
}

fn draw_dialog_btn(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    size: Vec2,
    primary: bool,
    enabled: bool,
    style: &ResolvedStyle,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let alpha = if !enabled {
        0.4
    } else if resp.hovered() {
        0.82
    } else {
        1.0
    };
    let bg = if primary {
        with_opacity(style.accent_deep, alpha)
    } else {
        with_opacity(style.sub_panel_bg, alpha)
    };
    let fg = if primary {
        with_opacity(style.tab_active_text, alpha)
    } else {
        with_opacity(style.text_secondary, alpha)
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
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        fg,
    );
    resp
}
