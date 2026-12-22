use std::time::Instant;

use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::ui::theme;
use crate::ui::{Action, UiFrame};

pub const QUICK_ACTIONS: &[(&str, IconId, &str)] = &[
    ("Summarize", IconId::TextAlignLeft, "Summarize briefly: "),
    ("Rephrase", IconId::NotePencil, "Rephrase this more clearly: "),
    ("To German", IconId::Translate, "Translate into German: "),
];

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 12.0);
    let streaming = app.ask.streaming_id.is_some();

    // Bottom input bar height adapts to wrapped lines (max 54px inner + 12px padding = 66px)
    let in_st = theme::body(design).wrap().no_ellipsis();
    let in_inner_w = (body.w - 50.0).max(40.0);
    let draft_text = app.ask.draft.text.clone();
    let raw_h = if draft_text.is_empty() { 18.0 } else { canvas.text_height(&draft_text, in_st, in_inner_w) };
    let in_inner_h = raw_h.clamp(18.0, 54.0);
    let form_h = in_inner_h + 12.0;
    let form_r = Rect::new(body.x, body.bottom() - form_h, body.w, form_h);

    // Optional error banner above input
    let err_h = if app.ask.error.is_some() { 20.0 } else { 0.0 };
    if let Some(err) = app.ask.error.clone() {
        let er = Rect::new(body.x + 2.0, form_r.y - 24.0, body.w - 4.0, 18.0);
        let st = theme::caption(design);
        let (ew, _) = canvas.measure_text(&err, st, er.w - 56.0);
        let ew = ew.min((er.w - 58.0).max(20.0));
        canvas.draw_text(&err, Rect::new(er.x, er.y, ew + 2.0, er.h), st, theme::ORANGE, Align::Left, VAlign::Middle);
        let link_r = Rect::new(er.x + ew + 6.0, er.y, 52.0, er.h);
        canvas.draw_text_underline("Settings", link_r, st, if ui.is_hovered("ask:err-set") { theme::LABEL } else { theme::ORANGE }, Align::Left, VAlign::Middle);
        ui.click("ask:err-set", link_r, Action::OpenSettingsSection("ask".into()));
    }

    // Message list area
    let list_r = Rect::new(body.x, body.y, body.w, (form_r.y - 8.0 - err_h - body.y).max(20.0));
    if app.ask.messages.is_empty() {
        canvas.draw_text(
            "Ask anything or use the clipboard",
            Rect::new(list_r.x, list_r.cy() - 22.0, list_r.w, 18.0),
            theme::heading_body(design).weight(400),
            theme::LABEL_2,
            Align::Center,
            VAlign::Middle,
        );
        // Quick action pills
        let st = theme::footnote(design);
        let mut widths = Vec::new();
        let mut total_w = 0.0;
        for (lbl, _, _) in QUICK_ACTIONS {
            let (tw, _) = canvas.measure_text(lbl, st, 150.0);
            let pw = (tw + 43.0).ceil();
            widths.push(pw);
            total_w += pw;
        }
        total_w += 6.0 * (QUICK_ACTIONS.len().saturating_sub(1)) as f32;
        let mut qx = list_r.cx() - total_w * 0.5;
        let qy = list_r.cy() + 6.0;
        for (i, ((lbl, ic, _), pw)) in QUICK_ACTIONS.iter().zip(widths.iter()).enumerate() {
            let pr = Rect::new(qx, qy, *pw, 28.0);
            let id = format!("ask:q:{i}");
            let sc = ui.press_scale(&id, false);
            if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(pr.cx(), pr.cy(), sc, sc); }
            canvas.fill_rrect(pr, 14.0, if ui.is_hovered(&id) { theme::FILL_2 } else { theme::FILL_1 });
            canvas.draw_icon(*ic, IconWeight::Bold, pr.x + 17.5, pr.cy(), 13.0, theme::LABEL_2);
            canvas.draw_text(lbl, Rect::new(pr.x + 30.0, pr.y, pr.w - 40.0, pr.h), st, theme::LABEL_2, Align::Left, VAlign::Middle);
            if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
            ui.click(id, pr, Action::AskQuickAction(i));
            qx += *pw + 6.0;
        }
    } else {
        // Compute message heights
        let b_st = theme::body(design).wrap().no_ellipsis();
        let max_bw = list_r.w * 0.85;
        let mut heights = Vec::with_capacity(app.ask.messages.len());
        let mut total_h = 0.0;
        for (i, msg) in app.ask.messages.iter().enumerate() {
            let is_last = i + 1 == app.ask.messages.len();
            let text_w = if msg.is_user {
                let (mw, _) = canvas.measure_text(&msg.content, b_st, max_bw - 24.0);
                mw.min(max_bw - 24.0).max(16.0)
            } else {
                list_r.w - 8.0
            };
            let th = canvas.text_height(&msg.content, b_st, text_w);
            let bh = if msg.is_user { th + 12.0 } else { th + if !is_last || !streaming { 20.0 } else { 4.0 } };
            heights.push((text_w, th, bh));
            total_h += bh + 8.0;
        }
        let max_scroll = (total_h - list_r.h).max(0.0);
        app.ask.scroll_y = app.ask.scroll_y.clamp(0.0, max_scroll);
        ui.scroll_area("ask-list", list_r, max_scroll, false);

        let copied_idx = app.ask.copied_msg.filter(|(_, u)| *u > Instant::now()).map(|(i, _)| i);
        ui.push_clip(list_r);
        canvas.with_clip(list_r, |c| {
            let mut y = list_r.y - app.ask.scroll_y;
            for (i, msg) in app.ask.messages.iter().enumerate() {
                let (tw, th, bh) = heights[i];
                let is_last = i + 1 == app.ask.messages.len();
                if y + bh >= list_r.y && y <= list_r.bottom() {
                    if msg.is_user {
                        let bw = tw + 24.0;
                        let br = Rect::new(list_r.right() - bw, y, bw, th + 12.0);
                        c.fill_rrect_corners(br, 14.0, 14.0, 4.0, 14.0, theme::FILL_2);
                        c.draw_text(&msg.content, br.inset(12.0, 6.0), b_st, theme::LABEL, Align::Left, VAlign::Top);
                    } else {
                        let tr = Rect::new(list_r.x + 4.0, y, tw, th);
                        c.draw_text(&msg.content, tr, b_st, theme::LABEL_2, Align::Left, VAlign::Top);
                        if streaming && is_last && ui.caret_blink_on {
                            let (cx, cy, _) = c.caret_pos(&msg.content, b_st, tw, msg.content.encode_utf16().count() as u32);
                            c.fill_rect(Rect::new(tr.x + cx + 2.0, tr.y + cy + 2.0, 2.0, 14.0), theme::LABEL_2);
                        }
                        if !(streaming && is_last) && !msg.content.is_empty() {
                            let row_r = Rect::new(list_r.x, y, list_r.w, bh);
                            let is_cp = copied_idx == Some(i);
                            if is_cp || ui.hovered_in_rect(row_r) {
                                let cp_r = Rect::new(list_r.x + 4.0, tr.bottom() + 2.0, 60.0, 16.0);
                                let col = if is_cp || ui.is_hovered(&format!("ask:cp:{i}")) { theme::LABEL_2 } else { theme::LABEL_4 };
                                c.draw_icon(if is_cp { IconId::Check } else { IconId::Copy }, IconWeight::Bold, cp_r.x + 6.0, cp_r.cy(), 11.0, col);
                                c.draw_text(if is_cp { "Copied" } else { "Copy" }, Rect::new(cp_r.x + 15.0, cp_r.y, 44.0, 16.0), theme::caption(design), col, Align::Left, VAlign::Middle);
                                ui.click(format!("ask:cp:{i}"), cp_r, Action::AskCopyMsg(i));
                            }
                        }
                    }
                }
                y += bh + 8.0;
            }
        });
        ui.pop_clip();
    }

    // Input bar
    canvas.fill_rrect(form_r, 16.0, theme::FILL_1);
    let in_r = Rect::new(form_r.x + 12.0, form_r.y + 6.0, in_inner_w, in_inner_h);
    let focused = ui.focused_input.as_deref() == Some("ask:draft");
    let total_in_h = canvas.text_height(&draft_text, in_st, in_inner_w);
    let max_in_scroll = (total_in_h - in_inner_h).max(0.0);
    app.ask.draft.scroll_y = app.ask.draft.scroll_y.clamp(0.0, max_in_scroll);
    if focused {
        let (_, cy_raw, ch_raw) = canvas.caret_pos(&draft_text, in_st, in_r.w, app.ask.draft.utf16_pos(app.ask.draft.cursor));
        if cy_raw + ch_raw - app.ask.draft.scroll_y > in_r.h {
            app.ask.draft.scroll_y = (cy_raw + ch_raw - in_r.h).min(max_in_scroll);
        } else if cy_raw - app.ask.draft.scroll_y < 0.0 {
            app.ask.draft.scroll_y = cy_raw.max(0.0);
        }
    }
    canvas.with_clip(in_r, |c| {
        if draft_text.is_empty() {
            c.draw_text("Ask anything …", in_r, in_st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            c.draw_text(&draft_text, Rect::new(in_r.x, in_r.y - app.ask.draft.scroll_y, in_r.w, total_in_h + 12.0), in_st, theme::LABEL, Align::Left, VAlign::Top);
        }
        if focused && ui.caret_blink_on {
            let (cx, cy, ch) = c.caret_pos(&draft_text, in_st, in_r.w, app.ask.draft.utf16_pos(app.ask.draft.cursor));
            c.fill_rect(Rect::new(in_r.x + cx, in_r.y + cy - app.ask.draft.scroll_y + 1.0, 1.5, (ch - 2.0).max(14.0)), theme::LABEL);
        }
    });
    ui.input_hit("ask:draft", in_r, 1);

    // Send / Stop circle button (24x24)
    let btn_r = Rect::new(form_r.right() - 30.0, form_r.bottom() - 30.0, 24.0, 24.0);
    let can_send = !draft_text.trim().is_empty();
    if streaming {
        canvas.fill_circle(btn_r.cx(), btn_r.cy(), 12.0, theme::FILL_3);
        canvas.draw_icon(IconId::Stop, IconWeight::Fill, btn_r.cx(), btn_r.cy(), 11.0, theme::LABEL);
        ui.click_tip("ask:go", btn_r, Action::AskSendOrStop, "Stop");
    } else {
        canvas.push_opacity(if can_send { 1.0 } else { 0.25 });
        canvas.fill_circle(btn_r.cx(), btn_r.cy(), 12.0, theme::LABEL);
        canvas.draw_icon(IconId::ArrowUp, IconWeight::Bold, btn_r.cx(), btn_r.cy(), 13.0, theme::NOTCH);
        canvas.pop_opacity();
        if can_send {
            ui.click_tip("ask:go", btn_r, Action::AskSendOrStop, "Send");
        }
    }
}
