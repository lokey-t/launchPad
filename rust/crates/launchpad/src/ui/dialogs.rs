use std::path::PathBuf;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::i18n::t;

use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    NewCategory,
    RenameCategory { category_id: String },
    RenameEntry { entry_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    DeleteCategory { category_id: String },
    DissolveFolder { folder_id: String },
    DeleteFile { entry_id: String, path: PathBuf },
    UninstallPlugin { plugin_id: String },
    EnablePlugin { plugin_id: String },
}

#[derive(Debug, Clone)]
pub enum ModalDialog {
    Prompt {
        kind: PromptKind,
        title: String,
        subtitle: String,
        field_label: String,
        hint: String,
        value: String,
        ok_label: String,
        request_focus: bool,
    },
    Confirm {
        kind: ConfirmKind,
        title: String,
        message: String,
    },
    Notify {
        title: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogOutcome {
    PromptConfirmed { kind: PromptKind, value: String },
    Confirmed(ConfirmKind),
    Dismissed,
}

impl ModalDialog {
    pub fn new_category() -> Self {
        Self::Prompt {
            kind: PromptKind::NewCategory,
            title: t("新建分类").to_string(),
            subtitle: "为常用应用建立清晰的分类，之后也可以随时重命名。".to_string(),
            field_label: "请输入分类名称".to_string(),
            hint: "例如：工作、设计、常用工具".to_string(),
            value: String::new(),
            ok_label: "创建分类".to_string(),
            request_focus: true,
        }
    }

    pub fn rename_category(category_id: String, current_name: &str) -> Self {
        Self::Prompt {
            kind: PromptKind::RenameCategory { category_id },
            title: "重命名分类".to_string(),
            subtitle: "为常用应用建立清晰的分类，之后也可以随时重命名。".to_string(),
            field_label: "分类名称：".to_string(),
            hint: "例如：工作、设计、常用工具".to_string(),
            value: current_name.to_string(),
            ok_label: t("确定").to_string(),
            request_focus: true,
        }
    }

    pub fn rename_entry(entry_id: String, current_name: &str) -> Self {
        Self::Prompt {
            kind: PromptKind::RenameEntry { entry_id },
            title: "修改名称".to_string(),
            subtitle: "只修改启动台中的显示名称，不会重命名磁盘文件。".to_string(),
            field_label: "显示名称".to_string(),
            hint: String::new(),
            value: current_name.to_string(),
            ok_label: t("确定").to_string(),
            request_focus: true,
        }
    }

    pub fn delete_category(category_id: String, category_name: &str, entry_count: usize) -> Self {
        Self::Confirm {
            kind: ConfirmKind::DeleteCategory { category_id },
            title: t("删除分类").to_string(),
            message: format!(
                "删除分类“{category_name}”？其中 {entry_count} 个条目将一并移除（磁盘文件不受影响）。"
            ),
        }
    }

    pub fn dissolve_folder(folder_id: String, folder_name: &str, child_count: usize) -> Self {
        Self::Confirm {
            kind: ConfirmKind::DissolveFolder { folder_id },
            title: t("解散文件夹").to_string(),
            message: format!(
                "解散文件夹“{folder_name}”？其中的 {child_count} 个应用将放回当前分类中。"
            ),
        }
    }

    pub fn delete_file(entry_id: String, path: &std::path::Path) -> Self {
        Self::Confirm {
            kind: ConfirmKind::DeleteFile {
                entry_id,
                path: path.to_path_buf(),
            },
            title: t("删除文件").to_string(),
            message: format!(
                "{}\n\n{}",
                t("将以下文件或文件夹移入回收站？这会删除磁盘上的实际内容，不只是启动台条目。"),
                path.display()
            ),
        }
    }

    pub fn uninstall_plugin(plugin_id: String, name: &str) -> Self {
        Self::Confirm {
            kind: ConfirmKind::UninstallPlugin { plugin_id },
            title: t("删除插件").to_string(),
            message: format!("{name}\n\n{}", t("移除插件程序，保留独立设置与数据。")),
        }
    }

    pub fn enable_plugin(plugin_id: String, title: &str, message: String) -> Self {
        Self::Confirm {
            kind: ConfirmKind::EnablePlugin { plugin_id },
            title: title.to_string(),
            message,
        }
    }

    pub fn notify(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Notify {
            title: title.into(),
            message: message.into(),
        }
    }
}

/// Renders a modal prompt / confirm / notify overlay matching `Services/PromptDialog.cs`.
/// Returns `Some(outcome)` when confirmed/cancelled; leaves `dialog` unchanged if still open.
pub fn render_modal_dialog(
    ui: &mut egui::Ui,
    window_rect: Rect,
    dialog: &mut Option<ModalDialog>,
    style: &ResolvedStyle,
    opacity: f32,
) -> Option<DialogOutcome> {
    let mut current = dialog.take()?;

    let backdrop_resp = ui.interact(
        window_rect,
        ui.make_persistent_id("modal_dialog_backdrop"),
        Sense::click(),
    );
    backdrop_resp.widget_info(|| egui::WidgetInfo::new(egui::Role::Pane));
    ui.painter().rect_filled(
        window_rect.shrink(1.0),
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(Color32::from_rgba_unmultiplied(0, 0, 0, 90), opacity),
    );

    let (title, body_text, has_input, has_cancel, ok_text) = match &current {
        ModalDialog::Prompt {
            title,
            subtitle,
            ok_label,
            ..
        } => (
            title.clone(),
            subtitle.clone(),
            true,
            true,
            ok_label.clone(),
        ),
        ModalDialog::Confirm { title, message, .. } => (
            title.clone(),
            message.clone(),
            false,
            true,
            t("确定").to_string(),
        ),
        ModalDialog::Notify { title, message } => (
            title.clone(),
            message.clone(),
            false,
            false,
            t("确定").to_string(),
        ),
    };

    let card_w = 424.0_f32.min((window_rect.width() - 32.0).max(260.0));
    let body_galley = ui.painter().layout(
        body_text,
        FontId::proportional(12.0),
        with_opacity(style.text_secondary, opacity),
        card_w - 56.0,
    );
    let body_h = body_galley.size().y;
    let input_block_h = if has_input { 104.0 } else { 0.0 };
    let card_h = (28.0 + 36.0 + body_h + 18.0 + input_block_h + 64.0 + 28.0)
        .min((window_rect.height() - 32.0).max(200.0));
    let card_rect = Rect::from_center_size(window_rect.center(), Vec2::new(card_w, card_h));

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return Some(DialogOutcome::Dismissed);
    }
    if backdrop_resp.clicked()
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !card_rect.contains(p))
    {
        return Some(DialogOutcome::Dismissed);
    }

    ui.painter().rect_filled(
        card_rect,
        CornerRadius::same(20),
        with_opacity(style.panel_bg, opacity),
    );
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(20),
        Stroke::new(1.0, with_opacity(style.border, opacity)),
        StrokeKind::Inside,
    );

    let inner = card_rect.shrink(28.0);
    // Header row: title + close button
    ui.painter().text(
        Pos2::new(inner.left(), inner.top() + 14.0),
        Align2::LEFT_CENTER,
        &title,
        FontId::proportional(20.0),
        with_opacity(style.text_primary, opacity),
    );
    let close_rect = Rect::from_min_size(
        Pos2::new(inner.right() - 30.0, inner.top()),
        Vec2::splat(30.0),
    );
    let close_resp = ui.interact(
        close_rect,
        ui.make_persistent_id("modal_close_btn"),
        Sense::click(),
    );
    close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("关闭")));
    if close_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            close_rect,
            CornerRadius::same(10),
            with_opacity(style.hover, opacity),
        );
    }
    ui.painter().text(
        close_rect.center(),
        Align2::CENTER_CENTER,
        "✕",
        FontId::proportional(13.0),
        with_opacity(style.text_secondary, opacity),
    );
    if close_resp.clicked() {
        return Some(DialogOutcome::Dismissed);
    }

    let mut y = inner.top() + 42.0;
    ui.painter().galley(
        Pos2::new(inner.left(), y),
        body_galley,
        Color32::TRANSPARENT,
    );
    y += body_h + 18.0;

    let mut can_confirm = true;
    let mut confirm_now = false;

    if let ModalDialog::Prompt {
        field_label,
        hint,
        value,
        request_focus,
        ..
    } = &mut current
    {
        ui.painter().text(
            Pos2::new(inner.left(), y + 8.0),
            Align2::LEFT_CENTER,
            field_label.as_str(),
            FontId::proportional(12.0),
            with_opacity(style.text_primary, opacity),
        );
        y += 24.0;
        let field_rect =
            Rect::from_min_size(Pos2::new(inner.left(), y), Vec2::new(inner.width(), 42.0));
        ui.painter().rect_filled(
            field_rect,
            CornerRadius::same(10),
            with_opacity(style.search_bg, opacity),
        );

        let mut field_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(field_rect.shrink2(Vec2::new(12.0, 9.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        field_ui.style_mut().visuals.weak_text_color = Some(with_opacity(style.text_hint, opacity));
        let edit_resp = field_ui.add(
            egui::TextEdit::singleline(value)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(14.0))
                .text_color(style.text_primary)
                .hint_text(field_label.as_str())
                .desired_width(inner.width() - 24.0)
                .char_limit(48),
        );
        if *request_focus {
            edit_resp.request_focus();
            *request_focus = false;
        }
        let field_border = if edit_resp.has_focus() {
            style.accent_deep
        } else {
            style.border
        };
        ui.painter().rect_stroke(
            field_rect,
            CornerRadius::same(10),
            Stroke::new(1.0, with_opacity(field_border, opacity)),
            StrokeKind::Inside,
        );
        y += 48.0;
        if !hint.is_empty() {
            ui.painter().text(
                Pos2::new(inner.left(), y + 8.0),
                Align2::LEFT_CENTER,
                hint.as_str(),
                FontId::proportional(11.0),
                with_opacity(style.text_hint, opacity),
            );
        }
        can_confirm = !value.trim().is_empty();
    }

    // Bottom buttons
    let btn_y = inner.bottom() - 40.0;
    let ok_w = 100.0;
    let ok_rect = Rect::from_min_size(
        Pos2::new(inner.right() - ok_w, btn_y),
        Vec2::new(ok_w, 40.0),
    );
    if has_cancel {
        let cancel_w = 84.0;
        let cancel_rect = Rect::from_min_size(
            Pos2::new(ok_rect.left() - 10.0 - cancel_w, btn_y),
            Vec2::new(cancel_w, 40.0),
        );
        let cancel_resp = ui.interact(
            cancel_rect,
            ui.make_persistent_id("modal_cancel_btn"),
            Sense::click(),
        );
        cancel_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("取消")));
        let bg = if cancel_resp.hovered() {
            style.hover
        } else {
            style.sub_panel_bg
        };
        if cancel_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(
            cancel_rect,
            CornerRadius::same(10),
            with_opacity(bg, opacity),
        );
        ui.painter().text(
            cancel_rect.center(),
            Align2::CENTER_CENTER,
            t("取消"),
            FontId::proportional(13.0),
            with_opacity(style.text_secondary, opacity),
        );
        if cancel_resp.clicked() {
            return Some(DialogOutcome::Dismissed);
        }
    }

    let ok_resp = ui.interact(
        ok_rect,
        ui.make_persistent_id("modal_ok_btn"),
        Sense::click(),
    );
    ok_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_confirm, &ok_text));
    let ok_alpha = if !can_confirm {
        opacity * 0.4
    } else if ok_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        opacity * 0.85
    } else {
        opacity
    };
    ui.painter().rect_filled(
        ok_rect,
        CornerRadius::same(10),
        with_opacity(style.accent_deep, ok_alpha),
    );
    ui.painter().text(
        ok_rect.center(),
        Align2::CENTER_CENTER,
        &ok_text,
        FontId::proportional(13.0),
        with_opacity(
            style.tab_active_text,
            if can_confirm { opacity } else { opacity * 0.5 },
        ),
    );
    if can_confirm && (ok_resp.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
        confirm_now = true;
    }

    if confirm_now {
        return Some(match current {
            ModalDialog::Prompt { kind, value, .. } => DialogOutcome::PromptConfirmed {
                kind,
                value: value.trim().to_string(),
            },
            ModalDialog::Confirm { kind, .. } => DialogOutcome::Confirmed(kind),
            ModalDialog::Notify { .. } => DialogOutcome::Dismissed,
        });
    }

    *dialog = Some(current);
    None
}
