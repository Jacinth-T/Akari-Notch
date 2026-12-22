use std::time::Instant;

use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::format;
use crate::ui::theme;
use crate::ui::{Action, UiFrame};

pub fn draw_paste_hint(canvas: &mut Canvas<'_>, ui: &mut UiFrame, id: &str, cx: f32, y: f32, nothing: bool, design: crate::state::DesignMode) {
    let label = if nothing { "No files on the clipboard" } else { "or Ctrl+V to paste" };
    let st = theme::caption(design);
    let (tw, _) = canvas.measure_text(label, st, 220.0);
    let w = tw + 20.0;
    let r = Rect::new(cx - w * 0.5, y, w, 18.0);
    let col = if ui.is_hovered(id) { theme::LABEL_2 } else { theme::LABEL_3 };
    canvas.draw_icon(IconId::ClipboardText, IconWeight::Bold, r.x + 6.0, r.cy(), 12.0, col);
    canvas.draw_text(label, Rect::new(r.x + 16.0, r.y, tw + 4.0, r.h), st, col, Align::Left, VAlign::Middle);
    ui.click(id, r, Action::ShelfPasteHint);
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 12.0);
    let nothing = app.shelf.nothing_flash_until.is_some_and(|t| t > Instant::now());

    if app.persisted.shelf.is_empty() {
        let sc: f32 = if app.drag_hovering { 1.015 } else { 1.0 };
        if (sc - 1.0).abs() > 0.001 {
            canvas.push_scale_around(body.cx(), body.cy(), sc, sc);
        }
        canvas.fill_rrect(body, 14.0, if app.drag_hovering { theme::FILL_2 } else { theme::FILL_1 });
        canvas.stroke_rrect_dashed(body.inset(0.75, 0.75), 14.0, 1.5, if app.drag_hovering { theme::LABEL_2 } else { theme::FILL_3 });
        canvas.draw_icon(IconId::Tray, IconWeight::Bold, body.cx(), body.cy() - 22.0, 22.0, if app.drag_hovering { theme::LABEL } else { theme::LABEL_3 });
        canvas.draw_text(
            if app.drag_hovering { "Release to drop" } else { "Drag files here" },
            Rect::new(body.x, body.cy() - 4.0, body.w, 18.0),
            theme::heading_body(design).weight(400),
            theme::LABEL_2,
            Align::Center,
            VAlign::Middle,
        );
        draw_paste_hint(canvas, ui, "sh:paste", body.cx(), body.cy() + 18.0, nothing, design);
        if (sc - 1.0).abs() > 0.001 {
            canvas.pop_transform();
        }
        return;
    }

    let card_w = 112.0;
    let gap = 8.0;
    let total_w = app.persisted.shelf.len() as f32 * card_w + app.persisted.shelf.len().saturating_sub(1) as f32 * gap;
    let max_scroll = (total_w - body.w).max(0.0);
    app.shelf.scroll_x = app.shelf.scroll_x.clamp(0.0, max_scroll);
    ui.scroll_area("shelf", body, max_scroll, true);

    let copied_key = app.shelf.copied_key.as_ref().filter(|(_, u)| *u > Instant::now()).map(|(k, _)| k.clone());

    ui.push_clip(body);
    canvas.with_clip(body, |c| {
        for (i, item) in app.persisted.shelf.iter().enumerate() {
            let cx = body.x + i as f32 * (card_w + gap) - app.shelf.scroll_x;
            if cx + card_w < body.x || cx > body.right() {
                continue;
            }
            let cr = Rect::new(cx, body.y, card_w, body.h);
            let hovered = ui.hovered_in_rect(cr);
            c.fill_rrect(cr, 14.0, theme::FILL_1);

            let top_r = Rect::new(cr.x, cr.y, cr.w, (cr.h - 38.0).max(20.0));
            let preview = app.shelf.previews.get(&item.path).and_then(|o| o.as_deref());
            if let Some(p_url) = preview {
                c.draw_data_url_cover(p_url, top_r, 14.0, 1.0);
            } else {
                let ic = convert_kind_icon(&item.kind);
                c.draw_icon(ic, IconWeight::Duotone, top_r.cx(), top_r.cy(), 30.0, theme::LABEL_2);
            }
            ui.click_tip(format!("sh:op:{}", item.path), top_r, Action::ShelfOpen(item.path.clone()), format!("Open {}", item.name));

            c.draw_text(
                &item.name,
                Rect::new(cr.x + 8.0, top_r.bottom() + 6.0, cr.w - 16.0, 14.0),
                theme::caption(design).weight(500),
                theme::LABEL,
                Align::Left,
                VAlign::Middle,
            );
            let foot_y = top_r.bottom() + 20.0;
            let sz_w = if hovered { (cr.w - 72.0).max(20.0) } else { 50.0 };
            c.draw_text(
                &format::format_bytes(item.size as f64, 0),
                Rect::new(cr.x + 8.0, foot_y, sz_w, 14.0),
                theme::caption(design).tabular(),
                theme::LABEL_3,
                Align::Left,
                VAlign::Middle,
            );

            if hovered {
                let is_cp = copied_key.as_deref() == Some(item.path.as_str());
                let icons = [
                    ("rv", IconId::FolderOpen, "Show in Explorer", Action::ShelfReveal(item.path.clone())),
                    ("cp", if is_cp { IconId::Check } else { IconId::Copy }, if is_cp { "Copied" } else { "Copy" }, Action::ShelfCopy(item.path.clone())),
                    ("ex", IconId::ArrowSquareOut, "Open", Action::ShelfOpen(item.path.clone())),
                ];
                for (j, (suf, ic, tip, act)) in icons.iter().enumerate() {
                    let ir = Rect::new(cr.right() - 62.0 + j as f32 * 19.0, foot_y - 3.0, 18.0, 18.0);
                    let id = format!("sh:{suf}:{}", item.path);
                    c.draw_icon(*ic, IconWeight::Bold, ir.cx(), ir.cy(), 12.0, if ui.is_hovered(&id) { theme::LABEL } else { theme::LABEL_3 });
                    ui.click_tip(id, ir, act.clone(), *tip);
                }

                // Top-right remove X
                let rm_r = Rect::new(cr.right() - 26.0, cr.y + 6.0, 20.0, 20.0);
                c.fill_circle(rm_r.cx(), rm_r.cy(), 10.0, theme::FILL_3);
                c.draw_icon(IconId::X, IconWeight::Bold, rm_r.cx(), rm_r.cy(), 10.0, theme::LABEL_2);
                ui.click_layer(format!("sh:rm:{}", item.path), rm_r, Action::ShelfRemove(item.path.clone()), 2);
            }
        }
    });
    ui.pop_clip();

    if app.drag_hovering {
        canvas.fill_rrect(body, 14.0, Color::rgba(0, 0, 0, 0.70));
        canvas.stroke_rrect_dashed(body.inset(0.75, 0.75), 14.0, 1.5, theme::LABEL_2);
        canvas.draw_text("Release to drop", body, theme::body(design), theme::LABEL, Align::Center, VAlign::Middle);
    }
}

pub fn convert_kind_icon(kind: &str) -> IconId {
    match kind {
        "image" => IconId::ImageSquare,
        "audio" => IconId::FileAudio,
        "video" => IconId::FileVideo,
        "document" => IconId::FileText,
        "table" => IconId::Table,
        _ => IconId::File,
    }
}
