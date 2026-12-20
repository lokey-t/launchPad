use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Vec2};
use lp_core::i18n::t;

use super::{HostUiEnv, MainWindowState};
use crate::ui::dialogs::ModalDialog;
use crate::ui::menu::build_category_menu;
use crate::ui::nav::{FocusTarget, NavCandidate, paint_focus_ring};
use crate::ui::style::{ResolvedStyle, with_opacity};

impl MainWindowState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_category_bar(
        &mut self,
        ui: &mut egui::Ui,
        header_rect: Rect,
        strip_rect: Rect,
        style: &ResolvedStyle,
        opacity: f32,
        nav_out: &mut Vec<NavCandidate>,
        blocked: bool,
        env: &HostUiEnv,
        now: Instant,
    ) -> bool {
        self.last_strip_rect = Some(strip_rect);
        let tab_ids = self.tab_ids_ordered();
        let tab_labels: Vec<String> = tab_ids.iter().map(|id| tab_labels_ref(self, id)).collect();

        let mut content_x = 0.0_f32;
        let mut tab_boxes: Vec<(Option<String>, String, egui::Galley, f32, f32)> = Vec::new();
        for (idx, cid) in tab_ids.into_iter().enumerate() {
            let selected = self.active_category_id == cid;
            let text_col = if selected {
                with_opacity(style.tab_active_text, opacity)
            } else {
                with_opacity(style.text_secondary, opacity)
            };
            let galley = ui.painter().layout_no_wrap(
                tab_labels[idx].clone(),
                FontId::proportional(13.0),
                text_col,
            );
            let pill_w = galley.size().x + 28.0;
            tab_boxes.push((
                cid,
                tab_labels[idx].clone(),
                (*galley).clone(),
                content_x,
                pill_w,
            ));
            content_x += pill_w + 6.0;
        }
        let total_tabs_w = (content_x - 6.0).max(0.0);
        self.category_pan
            .clamp((total_tabs_w - strip_rect.width()).max(0.0));

        if !blocked && ui.rect_contains_pointer(strip_rect) {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 0.01 && self.category_pan.on_wheel(wheel_y) {
                ui.ctx().request_repaint();
            }
        }

        let scrollable = self.category_pan.max_scroll_x > 0.;
        let mut any_hovered = false;
        let mut next_selected_tab = None;
        if blocked {
            self.category_pan.cancel_press();
        } else if scrollable {
            let origin = ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()));
            let pressed_tab = origin.filter(|p| strip_rect.contains(*p)).and_then(|p| {
                let x = p.x - strip_rect.left() + self.category_pan.scroll_x;
                tab_boxes
                    .iter()
                    .find(|(_, _, _, cx, w)| x >= *cx && x < *cx + *w)
                    .map(|(cid, ..)| cid.clone())
            });
            next_selected_tab = self
                .category_pan
                .handle_strip_pointer(ui, strip_rect, pressed_tab);
            any_hovered =
                self.category_pan.is_panning() || origin.is_some_and(|p| strip_rect.contains(p));
        }
        let drag_tab = self.drag_session.as_ref().and_then(|s| s.hovered_tab());
        let mut tab_context_menu: Option<(String, Pos2)> = None;
        self.last_tab_rects.clear();

        let clip_tabs = ui.painter().with_clip_rect(strip_rect);
        for (idx, (cid, _label, galley, cx, w)) in tab_boxes.into_iter().enumerate() {
            let x = strip_rect.left() + cx - self.category_pan.scroll_x;
            let rect =
                Rect::from_min_size(Pos2::new(x, strip_rect.top() + 3.0), Vec2::new(w, 28.0));
            self.last_tab_rects.push((cid.clone(), rect, cx, w));

            let vis = rect.intersect(strip_rect);
            if !vis.is_positive() {
                continue;
            }
            let resp = if blocked {
                None
            } else {
                let r = ui.interact(
                    vis,
                    ui.make_persistent_id(("cat_tab", idx, &cid)),
                    Sense::click(),
                );
                let selected_now = self.active_category_id == cid;
                let lbl = tab_labels_ref(self, &cid);
                r.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, true, selected_now, &lbl)
                });
                nav_out.push(NavCandidate {
                    target: FocusTarget::CategoryTab(cid.clone()),
                    rect: vis,
                });
                Some(r)
            };
            let is_hov = !self.category_pan.is_panning()
                && resp.as_ref().is_some_and(egui::Response::hovered);
            let drag_over = drag_tab == Some(&cid);
            if is_hov {
                any_hovered = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }

            let selected = self.active_category_id == cid;
            let bg = if selected {
                Some(style.tab_active_bg)
            } else if drag_over {
                Some(style.accent_light)
            } else if is_hov {
                Some(style.hover)
            } else {
                None
            };
            if let Some(bg_col) = bg {
                clip_tabs.rect_filled(rect, CornerRadius::same(14), with_opacity(bg_col, opacity));
            }
            if drag_over {
                clip_tabs.rect_stroke(
                    rect,
                    CornerRadius::same(14),
                    egui::Stroke::new(
                        1.5,
                        with_opacity(
                            if selected {
                                style.tab_active_text
                            } else {
                                style.accent
                            },
                            opacity,
                        ),
                    ),
                    egui::StrokeKind::Inside,
                );
            }
            let g_sz = galley.size();
            clip_tabs.galley(
                Pos2::new(
                    rect.center().x - g_sz.x * 0.5,
                    rect.center().y - g_sz.y * 0.5,
                ),
                std::sync::Arc::new(galley),
                Color32::TRANSPARENT,
            );
            if self.nav.show_focus_ring
                && self.nav.focused == Some(FocusTarget::CategoryTab(cid.clone()))
            {
                paint_focus_ring(&clip_tabs, rect, 14.0, style, opacity);
            }
            if let Some(r) = resp {
                if r.clicked() && !scrollable {
                    next_selected_tab = Some(cid.clone());
                }
                if r.secondary_clicked()
                    && let Some(cat_id) = cid
                {
                    let p = ui
                        .input(|i| i.pointer.interact_pos())
                        .unwrap_or(rect.center());
                    tab_context_menu = Some((cat_id, p));
                }
            }
        }

        if let Some(tab_id) = next_selected_tab {
            self.select_category(tab_id, env.system_dark, env.system_animations, now);
        }
        if let Some((cat_id, pos)) = tab_context_menu
            && let Some(cat) = self.config.categories.iter().find(|c| c.id == cat_id)
        {
            self.context_menu.open_at(pos, build_category_menu(cat));
        }

        // New Category ("＋") button
        let add_cat_rect = Rect::from_min_size(
            Pos2::new(strip_rect.right() + 4.0, header_rect.top() + 2.0),
            Vec2::splat(30.0),
        );
        let add_cat_resp = if blocked {
            None
        } else {
            let r = ui
                .interact(
                    add_cat_rect,
                    ui.make_persistent_id("new_category_btn"),
                    Sense::click(),
                )
                .on_hover_text(t("新建分类"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("新建分类")));
            nav_out.push(NavCandidate {
                target: FocusTarget::NewCategoryButton,
                rect: add_cat_rect,
            });
            Some(r)
        };
        let add_cat_hov = add_cat_resp.as_ref().is_some_and(egui::Response::hovered);
        if add_cat_hov {
            any_hovered = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(
            add_cat_rect,
            CornerRadius::same(15),
            with_opacity(
                if add_cat_hov {
                    style.hover
                } else {
                    style.search_bg
                },
                opacity,
            ),
        );
        ui.painter().text(
            add_cat_rect.center() - Vec2::new(0.0, 0.5),
            Align2::CENTER_CENTER,
            "＋",
            FontId::proportional(14.0),
            with_opacity(style.text_primary, opacity),
        );
        if self.nav.show_focus_ring && self.nav.focused == Some(FocusTarget::NewCategoryButton) {
            paint_focus_ring(ui.painter(), add_cat_rect, 15.0, style, opacity);
        }
        if let Some(r) = add_cat_resp
            && r.clicked()
        {
            self.dialog = Some(ModalDialog::new_category());
        }

        any_hovered
    }
}

pub(super) fn tab_labels_ref(state: &MainWindowState, cid: &Option<String>) -> String {
    match cid {
        None => t("全部").to_string(),
        Some(id) => state
            .config
            .categories
            .iter()
            .find(|c| &c.id == id)
            .map_or_else(String::new, |c| c.name.clone()),
    }
}
