use std::time::Duration;

use egui::{Align2, FontId, Rect, Stroke, Vec2};
use lp_core::{i18n::t, motion::duration_ms};
use lp_plugins::pages::browser::PageStatus;

use super::{HostUiEnv, MainWindowState};
use crate::ui::{
    settings::widgets::action_button,
    style::{ResolvedStyle, with_opacity},
};

#[derive(Default)]
pub(crate) struct PageDisplay {
    key: Option<(String, String, u64)>,
    pub rect: Option<Rect>,
    pub status: Option<PageStatus>,
    pub cancelled: bool,
    pub focused: bool,
}

impl MainWindowState {
    pub(crate) fn page_input_enabled(&self) -> bool {
        self.page.rect.is_some()
            && self.page.status == Some(PageStatus::Ready)
            && self.dialog.is_none()
            && self.icon_appearance_dialog.is_none()
            && !self.context_menu.is_open()
            && !self.search.is_open()
            && !self.is_dragging()
            && !self.plugins.as_ref().is_some_and(|p| p.panel.is_some())
    }

    /// Returns true when the page owns the grid area for this frame.
    pub(super) fn category_page(
        &mut self,
        ui: &mut egui::Ui,
        grid: &mut Rect,
        env: &HostUiEnv,
        style: &ResolvedStyle,
    ) -> bool {
        let key = self.active_category().and_then(|cat| {
            let binding = cat.plugin_page.as_ref()?;
            Some((
                cat.id.clone(),
                binding.clone(),
                env.plugins.as_ref()?.generation(),
            ))
        });
        if self.page.key != key {
            self.page = PageDisplay {
                key,
                ..Default::default()
            };
        }
        self.page.rect = None;
        if self.page.key.is_none()
            || self.search.is_open()
            || self.is_dragging()
            || self.folder.is_open_or_animating()
        {
            self.page.status = None;
            return false;
        }
        let status = self.page.status.unwrap_or(PageStatus::Loading);
        if !self.page.cancelled && matches!(status, PageStatus::Ready | PageStatus::Loading) {
            self.last_grid_layout = None;
            self.grid_scroll.set_immediate(0.);
            self.page.rect = Some(*grid);
            if status == PageStatus::Loading
                && !self
                    .active_category_id
                    .as_ref()
                    .is_some_and(|id| self.cached_pages.contains(id))
            {
                let motion = duration_ms(&self.config.animation_mode, env.system_animations, 1300.);
                let name = self
                    .active_category()
                    .map(|c| c.name.as_str())
                    .unwrap_or_default();
                if loading(ui, *grid, style, name, motion) {
                    self.page.cancelled = true;
                    self.page.rect = None;
                    ui.ctx().request_repaint();
                }
            }
            return true;
        }
        let text = if self.page.cancelled {
            t("已暂时显示文件列表。")
        } else {
            match status {
                PageStatus::Unavailable => t("插件页面不可用，已显示原有文件。"),
                PageStatus::MissingRuntime => {
                    t("页面无法启动，请确认已安装 Microsoft Edge WebView2 运行时。")
                }
                PageStatus::Timeout => t("页面加载超时，已恢复文件列表。"),
                _ => t("页面加载失败，已恢复文件列表。"),
            }
        };
        let banner = Rect::from_min_size(grid.min, Vec2::new(grid.width(), 76.));
        grid.min.y += 82.;
        ui.painter().rect_filled(banner, 12, style.panel_bg);
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(banner.shrink2(Vec2::new(12., 8.))),
            |ui| {
                ui.label(
                    egui::RichText::new(text)
                        .size(12.)
                        .color(style.text_secondary),
                );
                ui.horizontal_wrapped(|ui| {
                    let size = Vec2::new(85., 28.);
                    if action_button(ui, "page_retry", t("重试页面"), size, true, true, style)
                        .clicked()
                    {
                        self.page.cancelled = false;
                        self.page.status = None;
                        ui.ctx().request_repaint();
                    }
                    if action_button(
                        ui,
                        "page_restore",
                        t("恢复文件列表"),
                        size,
                        true,
                        false,
                        style,
                    )
                    .clicked()
                        && let Some(c) = self
                            .config
                            .categories
                            .iter_mut()
                            .find(|c| Some(&c.id) == self.active_category_id.as_ref())
                    {
                        c.plugin_page = None;
                        self.config_dirty = true;
                    }
                    if status == PageStatus::MissingRuntime
                        && action_button(
                            ui,
                            "page_runtime",
                            t("获取网页运行组件"),
                            size,
                            true,
                            false,
                            style,
                        )
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                            "https://developer.microsoft.com/microsoft-edge/webview2/",
                        ));
                    }
                });
            },
        );
        false
    }
}

fn loading(ui: &mut egui::Ui, rect: Rect, style: &ResolvedStyle, name: &str, motion: f32) -> bool {
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 18, style.panel_bg);
    let phase = if motion > 0. {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        ui.input(|i| (i.time * 1000. / motion as f64).fract() as f32) * std::f32::consts::TAU
    } else {
        0.
    };
    let width = (rect.width() - 48.).min(620.);
    let height = (rect.height() - 36.).min(264.);
    let body = Rect::from_center_size(rect.center(), Vec2::new(width, height));
    let ring = body.min + Vec2::new(15., 19.);
    p.circle_stroke(ring, 12., Stroke::new(2., style.border));
    let arc = (0..=20)
        .map(|i| ring + Vec2::angled(phase + i as f32 * 0.15) * 12.)
        .collect();
    p.add(egui::Shape::line(arc, Stroke::new(2.5, style.accent)));
    for (y, size, label, color) in [
        (0., 17., name, style.text_primary),
        (24., 12., t("正在准备页面…"), style.text_secondary),
    ] {
        p.text(
            body.min + Vec2::new(44., y),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(size),
            color,
        );
    }
    let col = (width - 16.) * 0.5;
    for i in 0..2 {
        let card = Rect::from_min_size(
            body.min + Vec2::new(i as f32 * (col + 16.), 56.),
            Vec2::new(col, height - 106.),
        );
        p.rect_filled(card, 12, style.sub_panel_bg);
        for (row, frac) in [0.35, 0.78, 0.88, 0.57].into_iter().enumerate() {
            let pos = card.min + Vec2::new(16., card.height() * (row as f32 + 0.6) / 4.5);
            p.rect_filled(
                Rect::from_min_size(pos, Vec2::new(frac * (col - 32.), 8.)),
                4,
                with_opacity(style.border, 0.75 + 0.2 * phase.sin()),
            );
        }
    }
    p.text(
        body.left_bottom() - Vec2::new(0., 15.),
        Align2::LEFT_CENTER,
        t("首次打开可能需要片刻"),
        FontId::proportional(12.),
        style.text_hint,
    );
    let buttons = Rect::from_min_size(
        body.right_bottom() - Vec2::new(160., 32.),
        Vec2::new(160., 32.),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            action_button(
                ui,
                "page_cancel",
                t("显示文件列表"),
                Vec2::new(110., 32.),
                true,
                false,
                style,
            )
            .clicked()
        },
    )
    .inner
}
