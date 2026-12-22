use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::state::{format, TimerMode};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};

const FOCUS_PRESETS: &[u64] = &[900, 1500, 2700];
const BREAK_PRESETS: &[u64] = &[300, 600, 900];

pub fn draw_live(canvas: &mut Canvas<'_>, app: &App, box_rect: Rect) {
    let t = &app.persisted.timer;
    let design = app.persisted.settings.design;
    let tint = if t.finished || t.mode == TimerMode::Break { theme::GREEN } else { theme::ORANGE };
    let ringing = app.timer.ringing;
    let pulse = if ringing { 0.35 + 0.65 * (0.5 + 0.5 * (app.ui.anim_time * 4.5).sin()) } else { 1.0 };

    canvas.push_opacity(pulse);
    let ic = if t.finished && ringing {
        (IconId::Alarm, IconWeight::Fill)
    } else if t.finished {
        (IconId::CheckCircle, IconWeight::Fill)
    } else {
        (IconId::Timer, IconWeight::Bold)
    };
    canvas.draw_icon(ic.0, ic.1, box_rect.x + 19.5, box_rect.cy(), 17.0, tint);
    canvas.pop_opacity();

    let label = if t.finished {
        "Done".to_string()
    } else {
        format::format_mmss_ceil(t.live_remaining())
    };
    canvas.draw_text(
        &label,
        Rect::new(box_rect.right() - 80.0, box_rect.y, 69.0, box_rect.h),
        theme::footnote(design).weight(600).tabular(),
        tint,
        Align::Right,
        VAlign::Middle,
    );
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 20.0, rect.y + 4.0, rect.w - 40.0, rect.h - 12.0);
    let t = &app.persisted.timer;
    let is_focus = t.mode == TimerMode::Focus;
    let tint = if is_focus { theme::ORANGE } else { theme::GREEN };

    if t.finished {
        let ringing = app.timer.ringing;
        let pulse = if ringing { 0.45 + 0.55 * (0.5 + 0.5 * (app.ui.anim_time * 4.5).sin()) } else { 1.0 };
        canvas.push_opacity(pulse);
        canvas.draw_icon(
            if ringing { IconId::Alarm } else { IconId::CheckCircle },
            IconWeight::Fill,
            body.x + 7.5,
            body.y + 14.0,
            15.0,
            tint,
        );
        canvas.pop_opacity();
        let title = if is_focus { "Focus finished" } else { "Break finished" };
        let st = theme::heading_footnote(design);
        let (tw, _) = canvas.measure_text(title, st, 200.0);
        canvas.draw_text(title, Rect::new(body.x + 23.0, body.y, tw + 4.0, 28.0), st, tint, Align::Left, VAlign::Middle);
        canvas.draw_text(
            &format!("· {}", format::format_mmss_ceil(t.duration as f64)),
            Rect::new(body.x + 28.0 + tw, body.y, 100.0, 28.0),
            theme::footnote(design).weight(500).tabular(),
            theme::LABEL_3,
            Align::Left,
            VAlign::Middle,
        );

        let bot_y = body.bottom() - 40.0;
        canvas.push_opacity(pulse);
        canvas.draw_text(
            "0:00",
            Rect::new(body.x, bot_y, 96.0, 40.0),
            theme::body(design).size(40.0).lh(40.0).weight(600).tracking(-0.03).tabular(),
            tint,
            Align::Left,
            VAlign::Middle,
        );
        canvas.pop_opacity();

        let bar_x = body.x + 112.0;
        let bar_w = body.right() - 56.0 - bar_x;
        canvas.fill_rrect(Rect::new(bar_x, bot_y + 17.5, bar_w, 5.0), 2.5, tint);

        let btn_r = Rect::new(body.right() - 40.0, bot_y, 40.0, 40.0);
        let (bg, fg, ic, w, act, tip) = if ringing {
            (tint.with_alpha(0.18), tint, IconId::SpeakerSimpleSlash, IconWeight::Fill, Action::TimerSilence, "Stop alarm")
        } else {
            (theme::FILL_1, theme::LABEL, IconId::X, IconWeight::Bold, Action::TimerDismiss, "Close")
        };
        let sc = ui.press_scale("tm:fin", false);
        if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(btn_r.cx(), btn_r.cy(), sc, sc); }
        canvas.fill_circle(btn_r.cx(), btn_r.cy(), 20.0, bg);
        canvas.draw_icon(ic, w, btn_r.cx(), btn_r.cy(), 17.0, fg);
        if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
        ui.click_tip("tm:fin", btn_r, act, tip);
        return;
    }

    // Setup / Running view
    let seg_opts = [
        ("Focus", Action::TimerMode(TimerMode::Focus)),
        ("Break", Action::TimerMode(TimerMode::Break)),
    ];
    widgets::draw_segmented(canvas, ui, "timer-mode", body.x, body.y + 2.0, &seg_opts, if is_focus { 0 } else { 1 }, false, design);

    // Right side: either MinutesInput or preset chips + edit pencil
    if app.timer.editing_custom {
        let form_x = body.right() - 102.0;
        let pill = Rect::new(form_x, body.y + 2.0, 72.0, 24.0);
        canvas.fill_rrect(pill, 12.0, theme::FILL_2);
        let in_r = Rect::new(pill.x + 8.0, pill.y, 32.0, 24.0);
        let val = app.timer.custom_input.text.clone();
        let st = theme::caption(design).weight(600).tabular();
        canvas.draw_text(&val, in_r, st, theme::LABEL, Align::Right, VAlign::Middle);
        if ui.focused_input.as_deref() == Some("timer:custom") && ui.caret_blink_on {
            let (full_w, _) = canvas.measure_text(&val, st, 40.0);
            let (cur_x, _, _) = canvas.caret_pos(&val, st, 40.0, app.timer.custom_input.utf16_pos(app.timer.custom_input.cursor));
            let text_left = (in_r.right() - full_w).max(in_r.x);
            let cx = (text_left + cur_x).clamp(in_r.x, in_r.right() - 1.0);
            canvas.fill_rect(Rect::new(cx, in_r.y + 5.0, 1.5, 14.0), theme::LABEL);
        }
        canvas.draw_text("min", Rect::new(in_r.right() + 4.0, pill.y, 24.0, 24.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        ui.input_hit("timer:custom", pill, 1);

        let mins = val.parse::<u64>().unwrap_or(0);
        let valid = (1..=180).contains(&mins);
        let ok_r = Rect::new(pill.right() + 6.0, body.y + 2.0, 24.0, 24.0);
        canvas.push_opacity(if valid { 1.0 } else { 0.3 });
        canvas.fill_circle(ok_r.cx(), ok_r.cy(), 12.0, tint.with_alpha(0.18));
        canvas.draw_icon(IconId::Check, IconWeight::Bold, ok_r.cx(), ok_r.cy(), 12.0, tint);
        canvas.pop_opacity();
        if valid {
            ui.click_tip("tm:apply", ok_r, Action::TimerSubmitCustom, "Apply");
        }
    } else {
        let presets = if is_focus { FOCUS_PRESETS } else { BREAK_PRESETS };
        let custom = t.custom_for(t.mode).filter(|c| !presets.contains(c));
        let mut cx = body.right() - 24.0;
        let edit_r = Rect::new(cx, body.y + 2.0, 24.0, 24.0);
        let edit_fg = if ui.is_hovered("tm:edit") { theme::LABEL } else { theme::LABEL_3 };
        if ui.is_hovered("tm:edit") {
            canvas.fill_circle(edit_r.cx(), edit_r.cy(), 12.0, theme::FILL_2);
        }
        canvas.draw_icon(IconId::PencilSimple, IconWeight::Bold, edit_r.cx(), edit_r.cy(), 12.0, edit_fg);
        ui.click_tip("tm:edit", edit_r, Action::TimerEditCustom, "Custom time (or scroll over the time)");
        cx -= 4.0;

        let mut all_chips: Vec<u64> = presets.to_vec();
        if let Some(c) = custom {
            all_chips.push(c);
        }
        for &sec in all_chips.iter().rev() {
            let lbl = format!("{}", sec / 60);
            let st = theme::caption(design).weight(500).tabular();
            let (tw, _) = canvas.measure_text(&lbl, st, 60.0);
            let cw = (tw + 20.0).max(28.0);
            cx -= cw;
            let cr = Rect::new(cx, body.y + 2.0, cw, 24.0);
            let active = t.duration == sec;
            let cid = format!("tm:p:{sec}");
            if active {
                canvas.fill_rrect(cr, 12.0, theme::FILL_2);
            } else if ui.is_hovered(&cid) {
                canvas.fill_rrect(cr, 12.0, theme::FILL_1);
            }
            canvas.draw_text(&lbl, cr, st, if active { theme::LABEL } else { theme::LABEL_3 }, Align::Center, VAlign::Middle);
            ui.click(cid, cr, Action::TimerPreset(sec));
            cx -= 4.0;
        }
    }

    // Bottom row: big 40px clock, progress bar, Reset + Start/Pause
    let bot_y = body.bottom() - 40.0;
    let rem = t.live_remaining();
    let running = t.ends_at.is_some();
    let editable = !running && (rem - t.duration as f64).abs() < 0.05;
    let clock_s = format::format_mmss_ceil(rem);
    let clock_st = theme::body(design).size(40.0).lh(40.0).weight(600).tracking(-0.03).tabular();
    let (cw, _) = canvas.measure_text(&clock_s, clock_st, 150.0);
    let clock_r = Rect::new(body.x, bot_y, cw.max(90.0), 40.0);
    canvas.draw_text(&clock_s, clock_r, clock_st, theme::LABEL, Align::Left, VAlign::Middle);
    if editable {
        ui.scroll_area("timer-clock", clock_r, 0.0, false);
    }

    let btns_w = 40.0 + 6.0 + 40.0;
    let bar_x = clock_r.right() + 16.0;
    let bar_w = (body.right() - btns_w - 16.0 - bar_x).max(20.0);
    let bar_r = Rect::new(bar_x, bot_y + 17.5, bar_w, 5.0);
    canvas.fill_rrect(bar_r, 2.5, theme::FILL_2);
    let prog = if t.duration > 0 { (1.0 - rem as f32 / t.duration as f32).clamp(0.0, 1.0) } else { 0.0 };
    if prog > 0.001 {
        canvas.fill_rrect(Rect::new(bar_r.x, bar_r.y, (bar_r.w * prog).max(5.0), 5.0), 2.5, tint);
    }

    // Reset button
    let rst_r = Rect::new(body.right() - 86.0, bot_y, 40.0, 40.0);
    canvas.push_opacity(if editable { 0.35 } else { 1.0 });
    let rst_bg = if !editable && ui.is_hovered("tm:rst") { theme::FILL_2 } else { theme::FILL_1 };
    canvas.fill_circle(rst_r.cx(), rst_r.cy(), 20.0, rst_bg);
    canvas.draw_icon(IconId::ArrowCounterClockwise, IconWeight::Bold, rst_r.cx(), rst_r.cy(), 16.0, theme::LABEL);
    canvas.pop_opacity();
    if !editable {
        ui.click_tip("tm:rst", rst_r, Action::TimerReset, "Reset");
    }

    // Start/Pause button
    let sp_r = Rect::new(body.right() - 40.0, bot_y, 40.0, 40.0);
    let sc = ui.press_scale("tm:go", false);
    if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(sp_r.cx(), sp_r.cy(), sc, sc); }
    canvas.fill_circle(sp_r.cx(), sp_r.cy(), 20.0, tint.with_alpha(0.18));
    canvas.draw_icon(if running { IconId::Pause } else { IconId::Play }, IconWeight::Fill, sp_r.cx(), sp_r.cy(), 18.0, tint);
    if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
    ui.click_tip("tm:go", sp_r, Action::TimerStartPause, if running { "Pause" } else { "Start" });
}
