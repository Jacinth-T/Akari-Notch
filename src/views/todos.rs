use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::ui::theme;
use crate::ui::{Action, UiFrame};

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);

    // Add task bar (h = 36)
    let bar = Rect::new(body.x, body.y, body.w, 36.0);
    canvas.fill_rrect(bar, theme::RADIUS_MD, theme::FILL_1);
    canvas.draw_icon(IconId::Plus, IconWeight::Bold, bar.x + 19.0, bar.cy(), 14.0, theme::LABEL_3);

    let open_count = app.persisted.todos.iter().filter(|t| !t.done).count();
    let count_s = format!("{open_count} open");
    let count_st = theme::caption(design).tabular();
    let (cw, _) = canvas.measure_text(&count_s, count_st, 80.0);
    canvas.draw_text(
        &count_s,
        Rect::new(bar.right() - cw - 12.0, bar.y, cw + 2.0, bar.h),
        count_st,
        theme::LABEL_3,
        Align::Right,
        VAlign::Middle,
    );

    let in_r = Rect::new(bar.x + 34.0, bar.y, (bar.w - 34.0 - cw - 20.0).max(40.0), bar.h);
    let focused = ui.focused_input.as_deref() == Some("todo:draft");
    let st = theme::body(design).no_ellipsis();
    let text = app.todos.draft.text.clone();
    let (cx_raw, _, _) = canvas.caret_pos(&text, st, 10_000.0, app.todos.draft.utf16_pos(app.todos.draft.cursor));
    if cx_raw - app.todos.draft.scroll_x > in_r.w - 2.0 {
        app.todos.draft.scroll_x = cx_raw - in_r.w + 4.0;
    } else if cx_raw - app.todos.draft.scroll_x < 0.0 {
        app.todos.draft.scroll_x = (cx_raw - 4.0).max(0.0);
    }
    canvas.with_clip(in_r, |c| {
        if text.is_empty() {
            c.draw_text("New task", in_r, st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            c.draw_text(&text, Rect::new(in_r.x - app.todos.draft.scroll_x, in_r.y, 10_000.0, in_r.h), st, theme::LABEL, Align::Left, VAlign::Middle);
        }
        if focused && ui.caret_blink_on {
            c.fill_rect(Rect::new(in_r.x + cx_raw - app.todos.draft.scroll_x, in_r.y + 9.0, 1.5, 18.0), theme::LABEL);
        }
    });
    ui.input_hit("todo:draft", in_r, 1);

    // List area
    let list_r = Rect::new(body.x - 4.0, bar.bottom() + 6.0, body.w + 8.0, (body.bottom() - bar.bottom() - 6.0).max(10.0));
    if app.persisted.todos.is_empty() {
        canvas.draw_text("All done", list_r, theme::heading_body(design).weight(400), theme::LABEL_3, Align::Center, VAlign::Middle);
        return;
    }

    let mut indices: Vec<usize> = (0..app.persisted.todos.len()).collect();
    indices.sort_by_key(|&i| {
        let t = &app.persisted.todos[i];
        if t.done { 2 } else if t.starred { 0 } else { 1 }
    });

    let row_h = 32.0;
    let max_scroll = (indices.len() as f32 * row_h - list_r.h).max(0.0);
    app.todos.scroll = app.todos.scroll.clamp(0.0, max_scroll);
    ui.scroll_area("todos", list_r, max_scroll, false);

    ui.push_clip(list_r);
    canvas.with_clip(list_r, |c| {
        for (pos, idx) in indices.iter().enumerate() {
            let ry = list_r.y + pos as f32 * row_h - app.todos.scroll;
            if ry + row_h < list_r.y || ry > list_r.bottom() {
                continue;
            }
            let item = &app.persisted.todos[*idx];
            let rr = Rect::new(list_r.x, ry, list_r.w, row_h);
            let hovered = ui.hovered_in_rect(rr);
            if hovered {
                c.fill_rrect(rr, 10.0, theme::FILL_1);
            }

            // Checkbox circle (18x18)
            let cb_r = Rect::new(rr.x + 8.0, rr.cy() - 9.0, 18.0, 18.0);
            if item.done {
                c.fill_circle(cb_r.cx(), cb_r.cy(), 9.0, theme::GREEN);
                c.draw_icon(IconId::Check, IconWeight::Bold, cb_r.cx(), cb_r.cy(), 11.0, theme::NOTCH);
            } else {
                c.stroke_circle(cb_r.cx(), cb_r.cy(), 8.25, 1.5, theme::LABEL_3);
            }
            ui.click_tip(format!("td:c:{}", item.id), cb_r, Action::TodoToggle(item.id.clone()), if item.done { "Mark as open" } else { "Done" });

            // Text
            let tr = Rect::new(cb_r.right() + 10.0, rr.y, (rr.w - 92.0).max(20.0), rr.h);
            if item.done {
                c.draw_text_strikethrough(&item.text, tr, theme::body(design), theme::LABEL_3, Align::Left, VAlign::Middle);
            } else {
                c.draw_text(&item.text, tr, theme::body(design), theme::LABEL, Align::Left, VAlign::Middle);
            }

            // Star
            let star_r = Rect::new(rr.right() - 56.0, rr.cy() - 12.0, 24.0, 24.0);
            if item.starred || hovered {
                let (col, w) = if item.starred { (theme::YELLOW, IconWeight::Fill) } else { (theme::LABEL_4, IconWeight::Bold) };
                c.draw_icon(IconId::Star, w, star_r.cx(), star_r.cy(), 14.0, col);
                ui.click_tip(format!("td:s:{}", item.id), star_r, Action::TodoStar(item.id.clone()), "Star");
            }

            // Delete
            let del_r = Rect::new(rr.right() - 30.0, rr.cy() - 12.0, 24.0, 24.0);
            if hovered {
                let col = if ui.is_hovered(&format!("td:d:{}", item.id)) { theme::LABEL_2 } else { theme::LABEL_4 };
                c.draw_icon(IconId::X, IconWeight::Bold, del_r.cx(), del_r.cy(), 13.0, col);
                ui.click_tip(format!("td:d:{}", item.id), del_r, Action::TodoDelete(item.id.clone()), "Delete");
            }
        }
    });
    ui.pop_clip();
}
