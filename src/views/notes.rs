use crate::app::App;
use crate::gfx::{Align, Canvas, Rect, VAlign};
use crate::ui::theme;
use crate::ui::UiFrame;

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);
    let area = Rect::new(body.x, body.y, body.w, (body.h - 22.0).max(20.0));
    canvas.fill_rrect(area, theme::RADIUS_MD, theme::FILL_1);

    let inner = area.inset(12.0, 10.0);
    let st = theme::body(design).wrap().no_ellipsis();
    let focused = ui.focused_input.as_deref() == Some("notes:body");
    let text = app.notes.buffer.text.clone();
    let total_h = canvas.text_height(&text, st, inner.w);
    let max_scroll = (total_h - inner.h).max(0.0);
    app.notes.buffer.scroll_y = app.notes.buffer.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("notes", area, max_scroll, false);

    // Keep caret visible if focused
    let (cx_raw, cy_raw, ch_raw) = canvas.caret_pos(&text, st, inner.w, app.notes.buffer.utf16_pos(app.notes.buffer.cursor));
    if focused {
        if cy_raw + ch_raw - app.notes.buffer.scroll_y > inner.h {
            app.notes.buffer.scroll_y = (cy_raw + ch_raw - inner.h).min(max_scroll);
        } else if cy_raw - app.notes.buffer.scroll_y < 0.0 {
            app.notes.buffer.scroll_y = cy_raw.max(0.0);
        }
    }

    canvas.with_clip(inner, |c| {
        if text.is_empty() {
            c.draw_text("Quick note …", inner, st, theme::LABEL_4, Align::Left, VAlign::Top);
        } else {
            if focused && app.notes.buffer.has_selection() {
                let (sa, sb) = app.notes.buffer.selection_range();
                let (xa, ya, ha) = c.caret_pos(&text, st, inner.w, app.notes.buffer.utf16_pos(sa));
                let (xb, yb, _) = c.caret_pos(&text, st, inner.w, app.notes.buffer.utf16_pos(sb));
                if (ya - yb).abs() < 1.0 {
                    c.fill_rect(Rect::new(inner.x + xa, inner.y + ya - app.notes.buffer.scroll_y, (xb - xa).max(2.0), ha), theme::LINK.with_alpha(0.32));
                } else {
                    c.fill_rect(Rect::new(inner.x, inner.y + ya - app.notes.buffer.scroll_y, inner.w, (yb - ya + ha).max(ha)), theme::LINK.with_alpha(0.20));
                }
            }
            c.draw_text(
                &text,
                Rect::new(inner.x, inner.y - app.notes.buffer.scroll_y, inner.w, total_h + 24.0),
                st,
                theme::LABEL,
                Align::Left,
                VAlign::Top,
            );
        }
        if focused && ui.caret_blink_on {
            c.fill_rect(
                Rect::new(inner.x + cx_raw, inner.y + cy_raw - app.notes.buffer.scroll_y + 1.0, 1.5, (ch_raw - 2.0).max(14.0)),
                theme::LABEL,
            );
        }
    });
    ui.input_hit("notes:body", area, 1);

    // Status bar
    let status_r = Rect::new(body.x + 4.0, area.bottom() + 6.0, body.w - 8.0, 16.0);
    let words = text.split_whitespace().count();
    let wc = format!("{words} {}", if words == 1 { "word" } else { "words" });
    canvas.draw_text(&wc, status_r, theme::caption(design).tabular(), theme::LABEL_3, Align::Left, VAlign::Middle);
    if app.notes.saved_until.is_some_and(|t| t > std::time::Instant::now()) {
        canvas.draw_text("Saved", status_r, theme::caption(design), theme::LABEL_3, Align::Right, VAlign::Middle);
    }
}
