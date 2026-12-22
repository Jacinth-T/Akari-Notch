use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::{format, TimerMode};
use crate::ui::theme;
use crate::ui::{Action, HitKind, HitZone, SliderTarget, UiFrame};
use crate::views::now_playing::draw_equalizer;

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 16.0);

    // Top row: Clock + Date (left), Weather summary (right)
    let (time_s, period) = format::format_time_parts_local(app.persisted.settings.units.clock);
    let time_st = theme::body(design).size(34.0).lh(36.0).weight(600).tracking(-0.03).tabular();
    let (tw, _) = canvas.measure_text(&time_s, time_st, 240.0);
    canvas.draw_text(
        &time_s,
        Rect::new(body.x, body.y, tw + 4.0, 36.0),
        time_st,
        theme::LABEL,
        Align::Left,
        VAlign::Bottom,
    );
    if !period.is_empty() {
        canvas.draw_text(
            period,
            Rect::new(body.x + tw + 4.0, body.y + 14.0, 40.0, 20.0),
            theme::title(design).weight(600),
            theme::LABEL_3,
            Align::Left,
            VAlign::Bottom,
        );
    }
    let date_s = format::local_date_long();
    canvas.draw_text(
        &date_s,
        Rect::new(body.x, body.y + 39.0, 260.0, 16.0),
        theme::footnote(design),
        theme::LABEL_3,
        Align::Left,
        VAlign::Middle,
    );

    // Weather button (right)
    let w_rect = Rect::new(body.right() - 220.0, body.y + 2.0, 220.0, 52.0);
    let w_scale = ui.press_scale("ov:weather", false);
    if (w_scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(w_rect.cx(), w_rect.cy(), w_scale, w_scale);
    }
    let unit = app.persisted.settings.units.temp;
    let place = app.persisted.settings.weather.as_ref();
    if let Some(fc) = &app.weather.forecast {
        let (icon, desc) = crate::state::weather::describe(fc.current.code, fc.current.day);
        let temp_s = format::format_temp(fc.current.temp, unit);
        let temp_st = theme::body(design).size(22.0).lh(24.0).weight(600).tracking(-0.02).tabular();
        let (ttw, _) = canvas.measure_text(&temp_s, temp_st, 100.0);
        canvas.draw_text(
            &temp_s,
            Rect::new(w_rect.right() - ttw, w_rect.y + 4.0, ttw + 2.0, 24.0),
            temp_st,
            theme::LABEL,
            Align::Right,
            VAlign::Middle,
        );
        canvas.draw_icon(icon, IconWeight::Fill, w_rect.right() - ttw - 17.0, w_rect.y + 16.0, 22.0, theme::LABEL);
        let loc_line = match place {
            Some(p) => format!("{} · {desc}", p.name),
            None => desc.to_string(),
        };
        canvas.draw_text(
            &loc_line,
            Rect::new(w_rect.x, w_rect.y + 34.0, w_rect.w, 16.0),
            theme::footnote(design),
            theme::LABEL_3,
            Align::Right,
            VAlign::Middle,
        );
    } else {
        canvas.fill_rrect(Rect::new(w_rect.right() - 64.0, w_rect.y + 6.0, 64.0, 22.0), 6.0, theme::FILL_1);
        let loc_line = match place {
            Some(p) => p.name.clone(),
            None => "Detecting location …".to_string(),
        };
        canvas.draw_text(
            &loc_line,
            Rect::new(w_rect.x, w_rect.y + 34.0, w_rect.w, 16.0),
            theme::footnote(design),
            theme::LABEL_3,
            Align::Right,
            VAlign::Middle,
        );
    }
    if (w_scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    ui.click_tip("ov:weather", w_rect, Action::NavigateTab("weather".into()), "Open weather");

    // Middle Activity card (h = 44)
    let act_r = Rect::new(body.x, body.y + 66.0, body.w, 44.0);
    let timer_active = app.persisted.timer.ends_at.is_some() || app.persisted.timer.finished;
    let call = app.snapshots.discord.call.as_ref();
    let np = app.media.np.as_ref();

    let (act_tab, has_activity) = if timer_active {
        (Some("timer"), true)
    } else if call.is_some() {
        (Some("discord"), true)
    } else if np.is_some() {
        (Some("media"), true)
    } else {
        (None, false)
    };

    let act_bg = if has_activity && ui.is_pressed("ov:act") {
        theme::FILL_3
    } else if has_activity && ui.is_hovered("ov:act") {
        theme::FILL_2
    } else {
        theme::FILL_1
    };
    let act_scale = if has_activity { ui.press_scale("ov:act", true) } else { 1.0 };
    if (act_scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(act_r.cx(), act_r.cy(), act_scale, act_scale);
    }
    canvas.fill_rrect(act_r, theme::RADIUS_MD, act_bg);

    if timer_active {
        let t = &app.persisted.timer;
        let is_focus = t.mode == TimerMode::Focus;
        let tint = if is_focus { theme::ORANGE } else { theme::GREEN };
        canvas.draw_icon(IconId::Timer, IconWeight::Bold, act_r.x + 24.0, act_r.cy(), 18.0, tint);
        let title_s = match (t.finished, is_focus) {
            (true, true) => "Focus finished",
            (true, false) => "Break finished",
            (false, true) => "Focus",
            (false, false) => "Break",
        };
        let detail_s = if t.finished {
            "Open to dismiss".to_string()
        } else {
            format!("{} left", format::format_mmss_ceil(t.live_remaining()))
        };
        canvas.draw_text(title_s, Rect::new(act_r.x + 48.0, act_r.y + 6.0, act_r.w - 64.0, 16.0), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
        canvas.draw_text(&detail_s, Rect::new(act_r.x + 48.0, act_r.y + 22.0, act_r.w - 64.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    } else if let Some(c) = call {
        canvas.draw_icon(IconId::DiscordLogo, IconWeight::Fill, act_r.x + 24.0, act_r.cy(), 18.0, theme::LABEL);
        let people = if c.members.len() == 1 { "1 person".to_string() } else { format!("{} people", c.members.len()) };
        let detail = match &c.guild_name {
            Some(g) if !g.is_empty() => format!("{g} · {people}"),
            _ => people,
        };
        canvas.draw_text(&c.channel_name, Rect::new(act_r.x + 48.0, act_r.y + 6.0, act_r.w - 92.0, 16.0), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
        canvas.draw_text(&detail, Rect::new(act_r.x + 48.0, act_r.y + 22.0, act_r.w - 92.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        draw_equalizer(canvas, act_r.right() - 28.0, act_r.cy() - 6.0, 12.0, &app.media.eq_values, theme::GREEN);
    } else if let Some(n) = np {
        let art_r = Rect::new(act_r.x + 10.0, act_r.y + 8.0, 28.0, 28.0);
        if let Some(src) = n.artwork.as_deref() {
            if canvas.draw_data_url_cover(src, art_r, 6.0, 1.0) {
            } else {
                canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 18.0, theme::LABEL_2);
            }
        } else {
            canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 18.0, theme::LABEL_2);
        }
        canvas.draw_text(&n.title, Rect::new(act_r.x + 48.0, act_r.y + 6.0, act_r.w - 92.0, 16.0), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
        canvas.draw_text(&n.artist, Rect::new(act_r.x + 48.0, act_r.y + 22.0, act_r.w - 92.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        let accent = Color::rgb_f(app.media.accent_rgb[0], app.media.accent_rgb[1], app.media.accent_rgb[2], 1.0);
        draw_equalizer(canvas, act_r.right() - 28.0, act_r.cy() - 6.0, 12.0, &app.media.eq_values, accent);
    } else {
        canvas.draw_text("Nothing playing", act_r, theme::heading_footnote(design).weight(400), theme::LABEL_3, Align::Center, VAlign::Middle);
    }
    if (act_scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    if let Some(tab) = act_tab {
        ui.click("ov:act", act_r, Action::NavigateTab(tab.into()));
    }

    // Bottom row: Focus/DND tile (150x46) + Volume slider tile (flex x 46)
    let row_y = body.y + 114.0;
    let f_rect = Rect::new(body.x, row_y, 150.0, 46.0);
    let focus = app.overview.focus.as_ref();
    let f_active = focus.is_some_and(|f| f.active);
    let f_enabled = focus.is_some();
    let f_scale = if f_enabled { ui.press_scale("ov:focus", false) } else { 1.0 };
    canvas.push_opacity(if f_enabled { 1.0 } else { 0.4 });
    if (f_scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(f_rect.cx(), f_rect.cy(), f_scale, f_scale);
    }
    canvas.fill_rrect(f_rect, theme::RADIUS_MD, if f_active { theme::LABEL } else { theme::FILL_1 });
    let ic_bg = if f_active { Color::rgba(0, 0, 0, 0.10) } else { theme::FILL_2 };
    let ic_fg = if f_active { theme::NOTCH } else { theme::LABEL };
    canvas.fill_circle(f_rect.x + 22.0, f_rect.cy(), 12.0, ic_bg);
    if !f_active {
        canvas.push_rotate_around(f_rect.x + 22.0, f_rect.cy(), -30.0);
    }
    canvas.draw_icon(IconId::Moon, IconWeight::Fill, f_rect.x + 22.0, f_rect.cy(), 14.0, ic_fg);
    if !f_active {
        canvas.pop_transform();
    }
    let f_title = if focus.is_some_and(|f| f.kind == "dnd") { "Do not disturb" } else { "Focus" };
    let f_sub = if f_active { "On" } else { "Off" };
    let f_sub_c = if f_active { Color::rgba(0, 0, 0, 0.55) } else { theme::LABEL_3 };
    canvas.draw_text(f_title, Rect::new(f_rect.x + 44.0, f_rect.y + 8.0, f_rect.w - 52.0, 16.0), theme::footnote(design).weight(600), ic_fg, Align::Left, VAlign::Middle);
    canvas.draw_text(f_sub, Rect::new(f_rect.x + 44.0, f_rect.y + 23.0, f_rect.w - 52.0, 14.0), theme::caption(design), f_sub_c, Align::Left, VAlign::Middle);
    if (f_scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    canvas.pop_opacity();
    if f_enabled {
        ui.click("ov:focus", f_rect, Action::ToggleFocusDnd);
    }

    // Volume tile
    let v_rect = Rect::new(f_rect.right() + 8.0, row_y, body.right() - (f_rect.right() + 8.0), 46.0);
    canvas.fill_rrect(v_rect, theme::RADIUS_MD, theme::FILL_1);
    let vol = app.overview.volume.as_ref();
    let muted = vol.is_some_and(|v| v.muted);
    let level = vol.map(|v| v.level.clamp(0.0, 1.0)).unwrap_or(0.0);

    let mute_r = Rect::new(v_rect.x + 6.0, v_rect.cy() - 14.0, 28.0, 28.0);
    let spk_icon = if muted || level <= 0.001 {
        IconId::SpeakerSimpleSlash
    } else if level < 0.34 {
        IconId::SpeakerNone
    } else if level < 0.67 {
        IconId::SpeakerLow
    } else {
        IconId::SpeakerHigh
    };
    let spk_col = if muted {
        theme::RED
    } else if ui.is_hovered("ov:mute") {
        theme::LABEL
    } else {
        theme::LABEL_2
    };
    canvas.draw_icon(spk_icon, IconWeight::Fill, mute_r.cx(), mute_r.cy(), 15.0, spk_col);
    if vol.is_some() {
        ui.click_tip("ov:mute", mute_r, Action::ToggleMasterMute, if muted { "Unmute" } else { "Mute" });
    }

    // Wide pill slider (`h-6`, white fill)
    let sl_r = Rect::new(mute_r.right() + 8.0, v_rect.cy() - 12.0, v_rect.right() - 52.0 - (mute_r.right() + 8.0), 24.0);
    canvas.fill_rrect(sl_r, 12.0, theme::FILL_2);
    if level > 0.001 && !muted {
        let fw = (sl_r.w * level).max(12.0);
        canvas.fill_rrect(Rect::new(sl_r.x, sl_r.y, fw, sl_r.h), 12.0, theme::LABEL);
    } else if level > 0.001 && muted {
        let fw = (sl_r.w * level).max(12.0);
        canvas.fill_rrect(Rect::new(sl_r.x, sl_r.y, fw, sl_r.h), 12.0, theme::LABEL_3);
    }
    if vol.is_some() {
        ui.push_hit(HitZone {
            id: "ov:vol".into(),
            rect: sl_r,
            kind: HitKind::Slider { id: "ov:vol".into(), rect: sl_r, min: 0.0, max: 1.0, step: 0.01, on_change: SliderTarget::MasterVolume },
            cursor: crate::ui::CursorKind::Pointer,
            tooltip: None,
            interactive: true,
            layer: 1,
        });
    }

    let pct_s = if vol.is_some() {
        format!("{}", (level * 100.0).round() as i32)
    } else {
        "–".into()
    };
    canvas.draw_text(
        &pct_s,
        Rect::new(sl_r.right() + 8.0, v_rect.y, 32.0, v_rect.h),
        theme::caption(design).weight(600).tabular(),
        theme::LABEL_2,
        Align::Right,
        VAlign::Middle,
    );
}
