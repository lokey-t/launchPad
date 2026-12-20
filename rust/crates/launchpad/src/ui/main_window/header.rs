use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::config::format_hotkey;
use lp_core::i18n::t;

use super::{HostRequest, HostUiEnv, MainWindowState};
use crate::ui::nav::{FocusTarget, NavCandidate, paint_focus_ring};
use crate::ui::style::{ResolvedStyle, with_opacity};

impl MainWindowState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header(
        &mut self,
        ui: &mut egui::Ui,
        style: &ResolvedStyle,
        opacity: f32,
        nav_out: &mut Vec<NavCandidate>,
        blocked: bool,
        env: &HostUiEnv,
        request: &mut HostRequest,
    ) {
        let now = Instant::now();
        let header_h = 34.0;
        let header_rect =
            Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), header_h));

        // Interact header background BEFORE child widgets so tabs, buttons, and search win hit-testing.
        let header_bg_resp = if blocked {
            None
        } else {
            let r = ui.interact(
                header_rect,
                ui.make_persistent_id("header_drag_area"),
                Sense::click_and_drag(),
            );
            r.widget_info(|| egui::WidgetInfo::new(egui::Role::TitleBar));
            Some(r)
        };

        let show_theme_btn = self.config.show_theme_button;
        let compact = header_rect.width() < 760.0;
        let search_w = if compact { 140.0 } else { 184.0 };
        let hotkey_text = format_hotkey(self.config.hotkey_modifiers, self.config.hotkey_key);
        let hotkey_galley = ui.painter().layout_no_wrap(
            hotkey_text,
            FontId::proportional(11.0),
            with_opacity(style.text_secondary, opacity),
        );
        let show_hotkey = header_rect.width() >= 700.0;
        let hotkey_w = if show_hotkey {
            hotkey_galley.size().x + 18.0
        } else {
            0.0
        };
        let theme_w = if show_theme_btn { 44.0 } else { 0.0 };
        let settings_w = 30.0;

        let mut right_w = search_w + 8.0 + settings_w;
        if show_hotkey {
            right_w += hotkey_w + 8.0;
        }
        if show_theme_btn {
            right_w += theme_w + 8.0;
        }

        let add_cat_btn_w = 30.0;
        let tabs_avail_w = (header_rect.width() - right_w - add_cat_btn_w - 14.0).max(80.0);
        let strip_rect = Rect::from_min_size(header_rect.min, Vec2::new(tabs_avail_w, header_h));

        let mut any_header_item_hovered = self.render_category_bar(
            ui,
            header_rect,
            strip_rect,
            style,
            opacity,
            nav_out,
            blocked,
            env,
            now,
        );

        // Right controls: layout from right to left
        let mut cursor_right = header_rect.right();

        // Settings gear (30x30)
        let settings_rect = Rect::from_min_size(
            Pos2::new(cursor_right - settings_w, header_rect.top() + 2.0),
            Vec2::splat(30.0),
        );
        cursor_right = settings_rect.left() - 8.0;
        let settings_resp = if blocked {
            None
        } else {
            let r = ui
                .interact(
                    settings_rect,
                    ui.make_persistent_id("header_settings_btn"),
                    Sense::click(),
                )
                .on_hover_text(t("设置"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("设置")));
            nav_out.push(NavCandidate {
                target: FocusTarget::SettingsButton,
                rect: settings_rect,
            });
            Some(r)
        };
        let set_hov = settings_resp.as_ref().is_some_and(egui::Response::hovered);
        if set_hov {
            any_header_item_hovered = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(
                settings_rect,
                CornerRadius::same(15),
                with_opacity(style.hover, opacity),
            );
        }
        paint_settings_gear_icon(
            ui.painter(),
            settings_rect.center(),
            with_opacity(style.text_secondary, opacity),
        );
        if self.nav.show_focus_ring && self.nav.focused == Some(FocusTarget::SettingsButton) {
            paint_focus_ring(ui.painter(), settings_rect, 15.0, style, opacity);
        }
        if let Some(r) = settings_resp
            && r.clicked()
        {
            self.open_settings_requested = true;
        }

        // Theme button (`ShowThemeButton`)
        if show_theme_btn {
            let theme_rect = Rect::from_min_size(
                Pos2::new(cursor_right - theme_w, header_rect.top() + 3.0),
                Vec2::new(theme_w, 28.0),
            );
            cursor_right = theme_rect.left() - 8.0;
            let theme_resp = if blocked {
                None
            } else {
                let r = ui
                    .interact(
                        theme_rect,
                        ui.make_persistent_id("header_theme_btn"),
                        Sense::click(),
                    )
                    .on_hover_text(t("主题中心"));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("主题")));
                nav_out.push(NavCandidate {
                    target: FocusTarget::ThemeButton,
                    rect: theme_rect,
                });
                Some(r)
            };
            let t_hov = theme_resp.as_ref().is_some_and(egui::Response::hovered);
            if t_hov {
                any_header_item_hovered = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().rect_filled(
                theme_rect,
                CornerRadius::same(8),
                with_opacity(
                    if t_hov {
                        style.hover
                    } else {
                        style.sub_panel_bg
                    },
                    opacity,
                ),
            );
            ui.painter().rect_stroke(
                theme_rect,
                CornerRadius::same(8),
                Stroke::new(1.0, with_opacity(style.border, opacity)),
                StrokeKind::Inside,
            );
            ui.painter().text(
                theme_rect.center(),
                Align2::CENTER_CENTER,
                t("主题"),
                FontId::proportional(12.0),
                with_opacity(style.text_secondary, opacity),
            );
            if self.nav.show_focus_ring && self.nav.focused == Some(FocusTarget::ThemeButton) {
                paint_focus_ring(ui.painter(), theme_rect, 8.0, style, opacity);
            }
            if let Some(r) = theme_resp
                && r.clicked()
            {
                self.open_theme_center_requested = true;
            }
        }

        // Hotkey pill
        if show_hotkey {
            let badge_rect = Rect::from_min_size(
                Pos2::new(cursor_right - hotkey_w, header_rect.top() + 4.0),
                Vec2::new(hotkey_w, 26.0),
            );
            cursor_right = badge_rect.left() - 8.0;
            ui.painter().rect_stroke(
                badge_rect,
                CornerRadius::same(8),
                Stroke::new(1.0, with_opacity(style.border, opacity)),
                StrokeKind::Inside,
            );
            let gs = hotkey_galley.size();
            ui.painter().galley(
                Pos2::new(
                    badge_rect.center().x - gs.x * 0.5,
                    badge_rect.center().y - gs.y * 0.5,
                ),
                hotkey_galley,
                Color32::TRANSPARENT,
            );
        }

        // Search box
        let search_rect = Rect::from_min_size(
            Pos2::new(cursor_right - search_w, header_rect.top() + 1.0),
            Vec2::new(search_w, 32.0),
        );
        ui.painter().rect_filled(
            search_rect,
            CornerRadius::same(10),
            with_opacity(style.search_bg, opacity),
        );
        paint_search_magnifier_icon(
            ui.painter(),
            Pos2::new(search_rect.left() + 14.0, search_rect.center().y),
            with_opacity(style.text_hint, opacity),
        );

        let text_area = Rect::from_min_max(
            Pos2::new(search_rect.left() + 26.0, search_rect.top() + 4.0),
            Pos2::new(search_rect.right() - 8.0, search_rect.bottom() - 4.0),
        );
        let mut search_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_area)
                .layout(Layout::left_to_right(Align::Center)),
        );
        search_ui.style_mut().visuals.weak_text_color =
            Some(with_opacity(style.text_hint, opacity));
        let hint_text = if compact {
            t("搜索应用")
        } else {
            t("搜索应用和电脑文件")
        };
        let search_id = ui.make_persistent_id("main_search_box");
        // Apply focus before TextEdit processes events, including typing on the first visible frame.
        if std::mem::take(&mut self.search.files.release_box) {
            self.search.request_box_focus = false;
            search_ui.memory_mut(|memory| memory.surrender_focus(search_id));
        } else if self.search.request_box_focus && !blocked {
            search_ui.memory_mut(|memory| memory.request_focus(search_id));
            self.search.request_box_focus = false;
        }
        let te = search_ui.add(
            egui::TextEdit::singleline(&mut self.search.query)
                .id(search_id)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(12.0))
                .text_color(style.text_primary)
                .hint_text(
                    egui::RichText::new(hint_text)
                        .color(with_opacity(style.text_hint, opacity))
                        .size(12.0),
                )
                .desired_width(text_area.width()),
        );
        if te.has_focus() {
            self.nav.focused = Some(FocusTarget::SearchBox);
        } else if self.nav.focused == Some(FocusTarget::SearchBox) && te.lost_focus() {
            self.nav.focused = None;
        }
        if te.hovered() {
            any_header_item_hovered = true;
        }
        if !blocked {
            nav_out.push(NavCandidate {
                target: FocusTarget::SearchBox,
                rect: search_rect,
            });
        }
        if te.changed() {
            self.search.refresh_results(
                &self.config,
                &self.config.animation_mode,
                env.system_animations,
                now,
            );
            if self.search.is_open() && self.folder.is_open_or_animating() {
                self.folder.close_now();
            }
            let query = self.search.query.clone();
            self.sync_plugin_search(&query, now);
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        if self.nav.show_focus_ring && self.nav.focused == Some(FocusTarget::SearchBox) {
            paint_focus_ring(ui.painter(), search_rect, 10.0, style, opacity);
        }

        // Empty header background interaction: click closes open folder, drag moves window.
        if let Some(hdr) = header_bg_resp
            && !any_header_item_hovered
        {
            if hdr.clicked() && self.folder.is_open_or_animating() {
                self.folder
                    .start_close(&self.config.animation_mode, env.system_animations, now);
            } else if hdr.drag_started_by(egui::PointerButton::Primary)
                && !self.folder.is_open_or_animating()
            {
                *request = HostRequest::StartDragMove;
            }
        }

        ui.allocate_space(Vec2::new(header_rect.width(), header_h));
    }
}

fn paint_search_magnifier_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let glass_center = center + Vec2::new(-1.0, -1.0);
    let r = 4.2;
    painter.circle_stroke(glass_center, r, Stroke::new(1.4, color));
    let dir = Vec2::splat(std::f32::consts::FRAC_1_SQRT_2);
    painter.line_segment(
        [glass_center + dir * r, glass_center + dir * (r + 3.6)],
        Stroke::new(1.5, color),
    );
}

fn paint_settings_gear_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.circle_stroke(center, 4.4, Stroke::new(1.4, color));
    painter.circle_stroke(center, 1.8, Stroke::new(1.2, color));
    for idx in 0..6 {
        let angle = (idx as f32) * std::f32::consts::TAU / 6.0;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [center + dir * 4.4, center + dir * 6.6],
            Stroke::new(1.6, color),
        );
    }
}
