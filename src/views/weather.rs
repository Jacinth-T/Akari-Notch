use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::state::{format, weather};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};

pub fn draw_place_search(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    app: &mut App,
    rect: Rect,
    compact: bool,
    can_cancel: bool,
) {
    let design = app.persisted.settings.design;
    let bar_h = 36.0;
    let bar = Rect::new(rect.x, rect.y, rect.w, bar_h);
    canvas.fill_rrect(bar, theme::RADIUS_MD, if compact { theme::FILL_2 } else { theme::FILL_1 });
    canvas.draw_icon(IconId::MagnifyingGlass, IconWeight::Bold, bar.x + 19.0, bar.cy(), 14.0, theme::LABEL_3);

    let mut rx = bar.right() - 8.0;
    if can_cancel {
        let cw = 48.0;
        rx -= cw;
        let cr = Rect::new(rx, bar.y + 6.0, cw, 24.0);
        canvas.draw_text("Cancel", cr, theme::caption(design), if ui.is_hovered("wx:cancel") { theme::LABEL_2 } else { theme::LABEL_3 }, Align::Center, VAlign::Middle);
        ui.click("wx:cancel", cr, Action::WeatherCancelSearch);
        rx -= 6.0;
    }
    rx -= 24.0;
    let ip_r = Rect::new(rx, bar.cy() - 12.0, 24.0, 24.0);
    if app.weather.locating {
        canvas.push_rotate_around(ip_r.cx(), ip_r.cy(), app.ui.anim_time * 360.0);
        canvas.draw_icon(IconId::CircleNotch, IconWeight::Bold, ip_r.cx(), ip_r.cy(), 13.0, theme::LABEL_2);
        canvas.pop_transform();
    } else {
        canvas.draw_icon(IconId::NavigationArrow, IconWeight::Fill, ip_r.cx(), ip_r.cy(), 13.0, if ui.is_hovered("wx:ip") { theme::LABEL } else { theme::LABEL_3 });
    }
    ui.click_tip("wx:ip", ip_r, Action::WeatherDetectIp, "Automatic via IP");

    let in_r = Rect::new(bar.x + 34.0, bar.y, (ip_r.x - 8.0 - (bar.x + 34.0)).max(40.0), bar_h);
    let st = theme::footnote(design).no_ellipsis();
    let focused = ui.focused_input.as_deref() == Some("weather:q");
    let q = app.weather.query.text.clone();
    canvas.with_clip(in_r, |c| {
        if q.is_empty() {
            c.draw_text("Search location, e.g. Berlin", in_r, st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            c.draw_text(&q, in_r, st, theme::LABEL, Align::Left, VAlign::Middle);
        }
        if focused && ui.caret_blink_on {
            let (cx, _, _) = c.caret_pos(&q, st, 1000.0, app.weather.query.utf16_pos(app.weather.query.cursor));
            c.fill_rect(Rect::new(in_r.x + cx, in_r.y + 10.0, 1.5, 16.0), theme::LABEL);
        }
    });
    ui.input_hit("weather:q", in_r, 1);

    let mut ry = bar.bottom() + 6.0;
    if q.trim().chars().count() < 2 {
        if !compact {
            canvas.draw_text("Which location should the weather show?", Rect::new(rect.x, ry + 8.0, rect.w, 18.0), theme::caption(design), theme::LABEL_3, Align::Center, VAlign::Middle);
        }
        return;
    }

    for (i, cand) in app.weather.results.iter().enumerate() {
        if ry + 32.0 > rect.bottom() + 4.0 { break; }
        let rr = Rect::new(rect.x, ry, rect.w, 32.0);
        let id = format!("wx:p:{i}");
        if ui.is_hovered(&id) {
            canvas.fill_rrect(rr, theme::RADIUS_SM, theme::FILL_1);
        }
        canvas.draw_icon(IconId::MapPin, IconWeight::Fill, rr.x + 18.0, rr.cy(), 12.0, theme::LABEL_3);
        let nw = canvas.measure_text(&cand.name, theme::footnote(design), 200.0).0;
        canvas.draw_text(&cand.name, Rect::new(rr.x + 32.0, rr.y, nw + 4.0, rr.h), theme::footnote(design), theme::LABEL, Align::Left, VAlign::Middle);
        if !cand.detail.is_empty() {
            canvas.draw_text(&cand.detail, Rect::new(rr.x + 40.0 + nw, rr.y, (rr.right() - (rr.x + 48.0 + nw)).max(0.0), rr.h), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        }
        ui.click(id, rr, Action::WeatherPickPlace(i));
        ry += 32.0;
    }
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 20.0, rect.y + 4.0, rect.w - 40.0, rect.h - 12.0);
    let place = app.persisted.settings.weather.clone();
    if app.weather.searching || (place.is_none() && app.weather.detect_failed) {
        draw_place_search(canvas, ui, app, body, false, place.is_some());
        return;
    }
    if app.weather.error {
        canvas.draw_text("Weather currently unavailable", body, theme::heading_body(design).weight(400), theme::LABEL_3, Align::Center, VAlign::Middle);
        return;
    }
    let (Some(fc), Some(p)) = (app.weather.forecast.clone(), place) else {
        let t = app.ui.anim_time;
        widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 8.0, 192.0, 40.0), t);
        widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 66.0, body.w, 80.0), t);
        return;
    };

    let unit = app.persisted.settings.units.temp;
    let (ic, desc) = weather::describe(fc.current.code, fc.current.day);

    // Current row
    canvas.draw_icon(ic, IconWeight::Fill, body.x + 19.0, body.y + 24.0, 38.0, theme::LABEL);
    let temp_s = format::format_temp(fc.current.temp, unit);
    let t_st = theme::body(design).size(34.0).lh(36.0).weight(600).tracking(-0.03).tabular();
    let tw = canvas.measure_text(&temp_s, t_st, 120.0).0;
    canvas.draw_text(&temp_s, Rect::new(body.x + 50.0, body.y + 6.0, tw + 4.0, 36.0), t_st, theme::LABEL, Align::Left, VAlign::Middle);

    let loc_x = body.x + 62.0 + tw;
    let loc_r = Rect::new(loc_x, body.y + 8.0, (body.right() - 120.0 - loc_x).max(40.0), 18.0);
    let loc_col = if ui.is_hovered("wx:loc") { theme::LABEL_2 } else { theme::LABEL };
    canvas.draw_icon(if p.auto { IconId::NavigationArrow } else { IconId::MapPin }, IconWeight::Fill, loc_r.x + 6.0, loc_r.cy(), 11.0, loc_col);
    canvas.draw_text(&p.name, Rect::new(loc_r.x + 16.0, loc_r.y, loc_r.w - 16.0, 18.0), theme::footnote(design).weight(500), loc_col, Align::Left, VAlign::Middle);
    ui.click_tip("wx:loc", loc_r, Action::WeatherOpenSearch, "Change location");
    let rcol_x = body.right() - 130.0;
    canvas.draw_text(desc, Rect::new(loc_x, body.y + 26.0, (rcol_x - 8.0 - loc_x).max(40.0), 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);

    // Right stats
    let stat_st = theme::caption(design).tabular().no_ellipsis();
    canvas.draw_text(&format!("feels like {}", format::format_temp(fc.current.feels, unit)), Rect::new(rcol_x, body.y + 2.0, 130.0, 14.0), stat_st, theme::LABEL_3, Align::Right, VAlign::Middle);
    let wind_s = format::format_wind(fc.current.wind, unit);
    let ww = canvas.measure_text(&wind_s, stat_st, 120.0).0.ceil() + 4.0;
    canvas.draw_text(&wind_s, Rect::new(body.right() - ww, body.y + 18.0, ww, 14.0), stat_st, theme::LABEL_3, Align::Right, VAlign::Middle);
    canvas.draw_icon(IconId::Wind, IconWeight::Bold, body.right() - ww - 8.0, body.y + 25.0, 11.0, theme::LABEL_3);
    if let Some(today) = fc.daily.first() {
        if today.rain > 0 {
            let rs = format!("{} %", today.rain);
            let rw = canvas.measure_text(&rs, stat_st, 80.0).0.ceil() + 4.0;
            canvas.draw_text(&rs, Rect::new(body.right() - rw, body.y + 34.0, rw, 14.0), stat_st, theme::LABEL_3, Align::Right, VAlign::Middle);
            canvas.draw_icon(IconId::Drop, IconWeight::Fill, body.right() - rw - 8.0, body.y + 41.0, 11.0, theme::LABEL_3);
        }
    }

    // 7-day grid
    let count = fc.daily.len().min(7);
    if count == 0 { return; }
    let gap = 4.0;
    let tile_w = (body.w - gap * (count as f32 - 1.0)) / count as f32;
    let tile_h = 84.0;
    let ty = body.bottom() - tile_h;
    for (i, d) in fc.daily.iter().take(7).enumerate() {
        let tr = Rect::new(body.x + i as f32 * (tile_w + gap), ty, tile_w, tile_h);
        if i == 0 {
            canvas.fill_rrect(tr, 10.0, theme::FILL_1);
        }
        let day_lbl = if i == 0 { "Today" } else { format::weekday_short(&d.date) };
        canvas.draw_text(day_lbl, Rect::new(tr.x, tr.y + 6.0, tr.w, 14.0), theme::caption(design), theme::LABEL_3, Align::Center, VAlign::Middle);
        let (dic, _) = weather::describe(d.code, true);
        canvas.draw_icon(dic, IconWeight::Fill, tr.cx(), tr.y + 34.0, 18.0, theme::LABEL_2);
        canvas.draw_text(&format::format_temp(d.max, unit), Rect::new(tr.x, tr.y + 48.0, tr.w, 14.0), theme::caption(design).weight(600).tabular(), theme::LABEL, Align::Center, VAlign::Middle);
        canvas.draw_text(&format::format_temp(d.min, unit), Rect::new(tr.x, tr.y + 62.0, tr.w, 14.0), theme::caption(design).tabular(), theme::LABEL_3, Align::Center, VAlign::Middle);
    }
}
