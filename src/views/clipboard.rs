use std::time::Instant;

use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::{format, now_ms};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};

pub const ROW_H: f32 = 146.0;
pub const PREVIEW_MAX_H: f32 = 290.0;
pub const PREVIEW_CHROME: f32 = 46.0;

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    if app.clipboard.items.is_empty() {
        canvas.draw_text(
            "Nothing copied yet",
            Rect::new(rect.x, rect.cy() - 18.0, rect.w, 18.0),
            theme::heading_body(design).weight(400),
            theme::LABEL_2,
            Align::Center,
            VAlign::Middle,
        );
        canvas.draw_text(
            "Text, links, images and files show up here",
            Rect::new(rect.x, rect.cy() + 2.0, rect.w, 16.0),
            theme::caption(design),
            theme::LABEL_3,
            Align::Center,
            VAlign::Middle,
        );
        return;
    }

    let hidden = app.is_presenting();
    let filter = app.clipboard.filter.clone();
    let filtered: Vec<_> = app
        .clipboard
        .items
        .iter()
        .filter(|i| {
            filter == "all"
                || i.kind == filter
                || (filter == "image" && i.thumbnail.is_some())
        })
        .cloned()
        .collect();

    let scroller_r = Rect::new(rect.x, rect.y + 4.0, rect.w, ROW_H - 4.0);
    if filtered.is_empty() {
        canvas.draw_text(
            "Nothing in this category",
            scroller_r,
            theme::heading_body(design).weight(400),
            theme::LABEL_3,
            Align::Center,
            VAlign::Middle,
        );
    } else {
        let card_w = 128.0;
        let gap = 8.0;
        let content_w = 32.0 + filtered.len() as f32 * card_w + (filtered.len().saturating_sub(1)) as f32 * gap;
        let max_scroll = (content_w - rect.w).max(0.0);
        app.clipboard.scroll_x = app.clipboard.scroll_x.clamp(0.0, max_scroll);
        ui.scroll_area("clipboard", scroller_r, max_scroll, true);

        let now = now_ms();
        let copied_hit = app.clipboard.copied_id.filter(|(_, u)| *u > Instant::now()).map(|(id, _)| id);

        ui.push_clip(scroller_r);
        canvas.with_clip(scroller_r, |c| {
            for (idx, item) in filtered.iter().enumerate() {
                let cx = rect.x + 16.0 + idx as f32 * (card_w + gap) - app.clipboard.scroll_x;
                if cx + card_w < rect.x || cx > rect.right() {
                    continue;
                }
                let card_r = Rect::new(cx, scroller_r.y, card_w, scroller_r.h);
                let is_img = item.thumbnail.is_some() && !hidden;
                let selected = app.clipboard.preview_id == Some(item.id);
                let card_id = format!("cl:card:{}", item.id);
                let card_hover = ui.hovered_in_rect(card_r);
                let sc = ui.press_scale(&card_id, false);
                if (sc - 1.0).abs() > 0.001 {
                    c.push_scale_around(card_r.cx(), card_r.cy(), sc, sc);
                }

                c.fill_rrect(card_r, 14.0, if card_hover { theme::FILL_2 } else { theme::FILL_1 });
                if is_img {
                    if let Some(src) = item.thumbnail.as_deref() {
                        c.draw_data_url_cover(src, card_r, 14.0, 1.0);
                    }
                    c.fill_linear_gradient_rect(
                        card_r,
                        true,
                        &[
                            (0.0, Color::rgba(0, 0, 0, 0.60)),
                            (0.45, Color::rgba(0, 0, 0, 0.0)),
                            (1.0, Color::rgba(0, 0, 0, 0.50)),
                        ],
                        14.0,
                    );
                }
                if selected {
                    c.stroke_rrect(card_r.inset(1.0, 1.0), 13.0, 2.0, theme::LABEL);
                }

                // Top row: kind icon + relative time (hidden on hover)
                let kind_ic = match item.kind {
                    "link" => IconId::LinkSimple,
                    "image" => IconId::ImageSquare,
                    "files" => IconId::Files,
                    _ => IconId::TextAa,
                };
                c.draw_icon(kind_ic, IconWeight::Bold, card_r.x + 19.0, card_r.y + 19.0, 14.0, if is_img { theme::LABEL } else { theme::LABEL_3 });
                if !card_hover {
                    let rel = format::format_relative_short(item.copied_at, now);
                    c.draw_text(
                        &rel,
                        Rect::new(card_r.x + 30.0, card_r.y + 12.0, card_r.w - 42.0, 14.0),
                        theme::caption(design),
                        if is_img { theme::LABEL_2 } else { theme::LABEL_3 },
                        Align::Right,
                        VAlign::Middle,
                    );
                }

                // Body
                let inner = Rect::new(card_r.x + 12.0, card_r.y + 36.0, card_r.w - 24.0, card_r.h - 48.0);
                if hidden {
                    widgets::draw_redacted(c, Rect::new(inner.x, inner.bottom() - 36.0, inner.w, 36.0), 3);
                } else {
                    match item.kind {
                        "image" => {
                            c.draw_text(&item.text, Rect::new(inner.x, inner.bottom() - 16.0, inner.w, 16.0), theme::caption(design).weight(500).tabular(), theme::LABEL_2, Align::Left, VAlign::Bottom);
                        }
                        "files" => {
                            let names: Vec<&str> = item.text.split('\n').collect();
                            let first = names.first().copied().unwrap_or("");
                            let ic = if item.folders == names.len() { IconId::Folder } else { file_icon(first) };
                            let mut by = inner.bottom();
                            if names.len() > 1 {
                                c.draw_text(&format!("+{} more", names.len() - 1), Rect::new(inner.x, by - 14.0, inner.w, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Bottom);
                                by -= 16.0;
                            }
                            let mut st = theme::footnote(design).weight(500).wrap();
                            st.ellipsis = true;
                            let (_, th) = c.measure_text(first, st, inner.w);
                            c.draw_text(first, Rect::new(inner.x, by - 32.0, inner.w, 32.0), st, theme::LABEL, Align::Left, clip_body_valign(th, 32.0));
                            if !is_img {
                                c.draw_icon(ic, IconWeight::Duotone, inner.x + 13.0, by - 50.0, 26.0, theme::LABEL_2);
                            }
                        }
                        "link" => {
                            let (host, rest) = split_url(&item.text);
                            let hy = if rest.is_empty() { inner.bottom() - 16.0 } else { inner.bottom() - 44.0 };
                            c.draw_text(&host, Rect::new(inner.x, hy, inner.w, 16.0), theme::footnote(design).weight(600), theme::LINK, Align::Left, VAlign::Middle);
                            if !rest.is_empty() {
                                let mut st = theme::caption(design).wrap();
                                st.ellipsis = true;
                                c.draw_text(&rest, Rect::new(inner.x, hy + 16.0, inner.w, 28.0), st, theme::LABEL_3, Align::Left, VAlign::Top);
                            }
                        }
                        _ => {
                            let mut st = theme::footnote(design).wrap();
                            st.ellipsis = true;
                            let (_, th) = c.measure_text(&item.text, st, inner.w);
                            c.draw_text(&item.text, Rect::new(inner.x, inner.bottom() - 48.0, inner.w, 48.0), st, theme::LABEL_2, Align::Left, clip_body_valign(th, 48.0));
                        }
                    }
                }

                // Copied overlay
                if copied_hit == Some(item.id) {
                    c.fill_rrect(card_r, 14.0, Color::rgba(0, 0, 0, 0.62));
                    c.draw_icon(IconId::Check, IconWeight::Bold, card_r.cx() - 26.0, card_r.cy(), 14.0, theme::LABEL);
                    c.draw_text("Copied", Rect::new(card_r.cx() - 14.0, card_r.cy() - 8.0, 60.0, 16.0), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
                }

                if (sc - 1.0).abs() > 0.001 {
                    c.pop_transform();
                }

                ui.click_tip(
                    card_id,
                    card_r,
                    Action::ClipCardClick(item.id),
                    if hidden { "Hidden" } else if is_img { "Preview" } else { item.text.as_str() },
                );

                // Hover action pills (top right)
                if card_hover {
                    let rm_r = Rect::new(card_r.right() - 28.0, card_r.y + 8.0, 20.0, 20.0);
                    c.fill_circle(rm_r.cx(), rm_r.cy(), 10.0, theme::FILL_3);
                    c.draw_icon(IconId::X, IconWeight::Bold, rm_r.cx(), rm_r.cy(), 10.0, if ui.is_hovered(&format!("cl:rm:{}", item.id)) { theme::LABEL } else { theme::LABEL_2 });
                    ui.click_layer(format!("cl:rm:{}", item.id), rm_r, Action::ClipRemove(item.id), 2);
                    if is_img {
                        let cp_r = Rect::new(rm_r.x - 24.0, card_r.y + 8.0, 20.0, 20.0);
                        c.fill_circle(cp_r.cx(), cp_r.cy(), 10.0, theme::FILL_3);
                        c.draw_icon(IconId::Copy, IconWeight::Bold, cp_r.cx(), cp_r.cy(), 10.0, if ui.is_hovered(&format!("cl:cp:{}", item.id)) { theme::LABEL } else { theme::LABEL_2 });
                        ui.click_layer(format!("cl:cp:{}", item.id), cp_r, Action::ClipCopy(item.id), 2);
                    }
                }
            }
        });
        ui.pop_clip();
    }

    // Expanded image preview pane below card row
    if !hidden {
        if let (Some(pid), Some(prev)) = (app.clipboard.preview_id, app.clipboard.preview.clone()) {
            let pw = app.clipboard.preview_w.max(40.0);
            let ph = app.clipboard.preview_h.max(40.0);
            let py = scroller_r.bottom() + 10.0;
            let pr = Rect::new(rect.cx() - pw * 0.5, py, pw, ph);
            canvas.draw_data_url_contain(&prev.src, pr, 12.0, 1.0);
            let bar_w = pw.max(240.0);
            let bar_r = Rect::new(rect.cx() - bar_w * 0.5, pr.bottom() + 6.0, bar_w, 24.0);
            canvas.draw_icon(IconId::ArrowsOutSimple, IconWeight::Bold, bar_r.x + 6.0, bar_r.cy(), 11.0, theme::LABEL_3);
            canvas.draw_text(
                &format!("{} × {}", prev.width, prev.height),
                Rect::new(bar_r.x + 16.0, bar_r.y, 120.0, 24.0),
                theme::caption(design).tabular(),
                theme::LABEL_3,
                Align::Left,
                VAlign::Middle,
            );
            widgets::draw_header_button(canvas, ui, "cl:pcp", Rect::new(bar_r.right() - 56.0, bar_r.cy() - 13.0, 26.0, 26.0), IconId::Copy, IconWeight::Bold, false, false, None, "Copy", Action::ClipCopy(pid));
            widgets::draw_header_button(canvas, ui, "cl:px", Rect::new(bar_r.right() - 26.0, bar_r.cy() - 13.0, 26.0, 26.0), IconId::X, IconWeight::Bold, false, false, None, "Close preview", Action::ClipClosePreview);
        }
    }
}

fn file_icon(name: &str) -> IconId {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "pdf" => IconId::FilePdf,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "pages" => IconId::FileDoc,
        "xls" | "xlsx" | "csv" | "ods" | "numbers" => IconId::FileXls,
        "zip" | "rar" | "7z" | "tar" | "gz" => IconId::FileArchive,
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" => IconId::FileAudio,
        "mp4" | "mov" | "mkv" | "avi" | "webm" => IconId::FileVideo,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "svg" | "ico" => IconId::ImageSquare,
        "ts" | "tsx" | "js" | "jsx" | "rs" | "py" | "cs" | "json" | "html" | "htm" | "css" | "yaml" | "yml" | "toml" | "sh" | "ps1" => IconId::FileCode,
        _ => IconId::File,
    }
}

fn clip_body_valign(measured_h: f32, box_h: f32) -> VAlign {
    if measured_h.is_finite() && measured_h > box_h + 0.5 {
        VAlign::Top
    } else {
        VAlign::Bottom
    }
}

fn split_url(url: &str) -> (String, String) {
    let s = url.trim();
    let without_scheme = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let (host, rest) = match without_scheme.find(['/', '?', '#']) {
        Some(i) => (&without_scheme[..i], &without_scheme[i..]),
        None => (without_scheme, ""),
    };
    let host = host.strip_prefix("www.").unwrap_or(host).to_string();
    let rest = if rest == "/" { String::new() } else { rest.to_string() };
    (host, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_body_anchors_short_text_bottom_and_overflowing_text_top() {
        assert!(matches!(clip_body_valign(16.0, 48.0), VAlign::Bottom));
        assert!(matches!(clip_body_valign(48.0, 48.0), VAlign::Bottom));
        assert!(matches!(clip_body_valign(64.0, 48.0), VAlign::Top));
        assert!(matches!(clip_body_valign(40.0, 32.0), VAlign::Top));
        assert!(matches!(clip_body_valign(f32::NAN, 48.0), VAlign::Bottom));
    }
}
