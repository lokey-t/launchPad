use super::*;
use lp_core::config::AppEntry;
use std::path::PathBuf;

#[derive(Default)]
pub struct FilePane {
    pub source: Option<lp_search::Source>,
    pub results: lp_search::Results,
    pub columns: usize,
    pub release_box: bool,
    index: Option<lp_search::Search>,
    icons: Option<IconLoader>,
    preferred: Vec<PathBuf>,
    pending: bool,
    scroll: SmoothScrollState,
    thumb: ThumbMotionState,
    failed: bool,
}

impl FilePane {
    pub(super) fn cancel(&mut self) {
        if let Some(index) = &self.index {
            index.set_query("", vec![])
        }
        if let Some(loader) = &mut self.icons {
            loader.cancel_pending()
        }
        self.results = Default::default();
        self.pending = false;
        self.release_box = false;
        self.scroll = Default::default();
    }
    pub(super) fn queue(&mut self, config: &LauncherConfig) {
        self.cancel();
        self.preferred.clear();
        for cat in &config.categories {
            for entry in cat.visible_entries() {
                let items = match entry {
                    AppEntry::App(item) => std::slice::from_ref(item),
                    AppEntry::Folder(folder) => folder.items.as_slice(),
                    AppEntry::Unknown(_) => continue,
                };
                self.preferred.extend(
                    items
                        .iter()
                        .filter_map(|a| a.path.as_ref())
                        .map(PathBuf::from),
                );
            }
        }
        self.pending = true;
        self.results.indexing = self.index.is_none();
    }
    pub(crate) fn poll(&mut self, ctx: &egui::Context, query: &str) {
        if self.pending
            && let Some(source) = self.source.clone()
        {
            if self.index.is_none() {
                let c = ctx.clone();
                self.index = lp_search::Search::start(source, move || c.request_repaint()).ok();
                self.failed = self.index.is_none();
            }
            if let Some(index) = &self.index {
                index.set_query(query, std::mem::take(&mut self.preferred));
            }
            self.pending = false;
        }
        if let Some(r) = self.index.as_ref().and_then(lp_search::Search::poll) {
            self.results = r;
        }
        if let Some(loader) = &mut self.icons {
            loader.poll(ctx);
        }
    }

    pub(super) fn step(&mut self, now: Instant) {
        self.scroll.step(now);
        self.thumb.step(now);
    }

    pub(super) fn animating(&self) -> bool {
        self.scroll.is_animating() || self.thumb.is_animating()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        style: &ResolvedStyle,
        opacity: f32,
        mode: &str,
        animations: bool,
        focus: Option<&FocusTarget>,
        show_ring: bool,
        actions: &mut Vec<SearchUiAction>,
    ) {
        let paint = ui.painter().with_clip_rect(area);
        let primary = with_opacity(style.text_primary, opacity);
        let muted = with_opacity(style.text_hint, opacity);
        let accent = with_opacity(style.accent, opacity);
        let y = area.top() + 16.;
        let label = if self.failed {
            t("搜索暂时不可用").to_string()
        } else if self.results.indexing {
            format!(
                "{} · {}",
                t("正在建立本地索引，结果持续补充"),
                self.results.count
            )
        } else {
            format!(
                "{} {}  ·  {} {}",
                t("已索引"),
                self.results.count,
                t("匹配"),
                self.results.total
            )
        };
        let label = if self.results.total > 100 {
            format!("{} · {}", label, t("显示前100项，请输入更多关键词"))
        } else {
            label
        };
        let refresh =
            Rect::from_center_size(egui::pos2(area.right() - 50., y), egui::vec2(98., 26.));
        let response = ui.interact(refresh, ui.scope_id().with("refresh_files"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("刷新索引")));
        paint.rect_filled(
            refresh,
            7.,
            with_opacity(
                if response.hovered() {
                    style.hover
                } else {
                    style.sub_panel_bg
                },
                opacity,
            ),
        );
        paint.text(
            refresh.center(),
            Align2::CENTER_CENTER,
            t("刷新索引"),
            FontId::proportional(12.),
            accent,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && let Some(index) = &self.index
        {
            index.refresh();
            self.results.indexing = true;
        }
        let heading = paint.text(
            egui::pos2(area.left() + 2., y),
            Align2::LEFT_CENTER,
            t("电脑文件"),
            FontId::proportional(13.),
            primary,
        );
        let status = Rect::from_min_max(
            egui::pos2(heading.right() + 12., area.top()),
            egui::pos2(refresh.left() - 6., area.top() + 32.),
        );
        let hint = if self.results.degraded {
            format!("{} · {}", label, t("部分目录无权访问或不可用"))
        } else {
            label
        };
        paint.with_clip_rect(status).text(
            egui::pos2(status.left(), y),
            Align2::LEFT_CENTER,
            &hint,
            FontId::proportional(11.),
            muted,
        );
        ui.interact(status, ui.scope_id().with("file_status"), Sense::hover())
            .on_hover_text(hint);
        let mut rect = area;
        rect.min.y += 36.;
        if !rect.is_positive() {
            return;
        }
        if self.results.files.is_empty() {
            let empty = if self.failed {
                "搜索暂时不可用"
            } else if self.results.indexing {
                "索引建立中，暂未找到匹配文件"
            } else {
                "未找到匹配文件"
            };
            paint.text(
                rect.center(),
                Align2::CENTER_CENTER,
                t(empty),
                FontId::proportional(13.),
                muted,
            );
            return;
        }
        let loader = self
            .icons
            .get_or_insert_with(|| IconLoader::search(ui.ctx().clone()));
        let painter = paint.with_clip_rect(rect);
        let height = 48.;
        let total = height * self.results.files.len() as f32;
        self.scroll.clamp_bounds((total - rect.height()).max(0.));
        if ui.rect_contains_pointer(rect) {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            if delta.abs() > 0.01
                && self
                    .scroll
                    .on_wheel(delta, rect.height(), mode, animations, Instant::now())
            {
                ui.ctx().request_repaint()
            }
        }
        if show_ring
            && let Some(FocusTarget::SearchFile(path)) = focus
            && let Some(i) = self.results.files.iter().position(|f| f.path == *path)
        {
            self.scroll
                .ensure_visible(i as f32 * height, (i + 1) as f32 * height, rect.height());
        }
        for (i, file) in self.results.files.iter().enumerate() {
            let row = Rect::from_min_size(
                egui::pos2(
                    rect.left(),
                    rect.top() + i as f32 * height - self.scroll.offset,
                ),
                egui::vec2(rect.width() - 8., height - 3.),
            );
            if !rect.intersects(row) {
                continue;
            }
            let path = file.path.to_string_lossy();
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            let resp = ui.interact(
                row.intersect(rect),
                ui.scope_id().with(("search_file", &file.path)),
                Sense::click(),
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &*name));
            if resp.hovered() {
                painter.rect_filled(row, 8., with_opacity(style.hover, opacity));
            }
            if resp
                .on_hover_text(&*path)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(SearchUiAction::Locate(file.path.clone()));
            }
            if show_ring && matches!(focus,Some(FocusTarget::SearchFile(p)) if p==&file.path) {
                paint_focus_ring(&painter, row, 8., style, opacity)
            }
            let icon = Rect::from_center_size(
                egui::pos2(row.left() + 23., row.center().y),
                Vec2::splat(28.),
            );
            let key = IconKey {
                path: path.to_string(),
                custom_icon_path: None,
                size_px: (28. * ui.ctx().pixels_per_point()).round() as u32,
            };
            if let Some(tex) = loader.get_or_request(key) {
                paint_texture_fit(&painter, tex, icon, opacity)
            } else {
                paint_app_placeholder(&painter, icon, &name, style, opacity)
            }
            let details = metadata(file);
            let text = painter.text(
                egui::pos2(row.right() - 8., row.center().y),
                Align2::RIGHT_CENTER,
                details,
                FontId::proportional(11.),
                muted,
            );
            let clipped = painter.with_clip_rect(Rect::from_min_max(
                row.min,
                egui::pos2(text.left() - 12., row.bottom()),
            ));
            clipped.text(
                egui::pos2(icon.right() + 10., row.top() + 13.),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(13.),
                primary,
            );
            clipped.text(
                egui::pos2(icon.right() + 10., row.top() + 31.),
                Align2::LEFT_CENTER,
                path,
                FontId::proportional(10.5),
                muted,
            );
        }
        if total > rect.height() {
            paint_overlay_scrollbar(
                ui,
                rect,
                total,
                &mut self.scroll,
                &mut self.thumb,
                style,
                opacity,
                mode,
                animations,
                "file_rows",
            )
        }
    }
}

fn metadata(file: &lp_search::File) -> String {
    let size = match file.size {
        None => t("文件夹").to_string(),
        Some(n) if n < 1024 => format!("{n} B"),
        Some(n) if n < 1024 * 1024 => format!("{:.1} KB", n as f64 / 1024.),
        Some(n) if n < 1024 * 1024 * 1024 => format!("{:.1} MB", n as f64 / 1048576.),
        Some(n) => format!("{:.1} GB", n as f64 / 1073741824.),
    };
    match time::OffsetDateTime::from_unix_timestamp(file.modified) {
        Ok(dt) => format!("{size}    ·    {}", dt.date()),
        Err(_) => size,
    }
}
