use std::time::Instant;

use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::format;
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, SliderTarget, UiFrame};
use crate::views::shelf::{convert_kind_icon, draw_paste_hint};

pub fn targets_for(kind: &str) -> &'static [&'static str] {
    match kind {
        "image" => &["png", "jpg", "webp", "ico", "bmp", "dds"],
        "audio" => &["mp3", "m4a", "wav", "flac"],
        "video" => &["mp4", "webm", "gif", "mp3"],
        "document" => &["pdf", "docx", "txt", "md", "html"],
        "table" => &["xlsx", "csv", "pdf", "json", "html"],
        _ => &[],
    }
}

pub fn same_format(ext: &str, target: &str) -> bool {
    let norm = |s: &str| match s {
        "jpeg" => "jpg".to_string(),
        "tif" => "tiff".to_string(),
        "htm" => "html".to_string(),
        "markdown" => "md".to_string(),
        "xlsm" => "xlsx".to_string(),
        o => o.to_string(),
    };
    norm(&ext.to_lowercase()) == norm(&target.to_lowercase())
}

pub fn common_kind(files: &[crate::backend::convert::FileInfo]) -> Option<&str> {
    let first = files.first()?.kind;
    if first == "other" { return None; }
    if files.iter().all(|f| f.kind == first) { Some(first) } else { None }
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);
    if app.convert.units_mode {
        draw_units(canvas, ui, app, body, design);
        return;
    }

    let nothing = app.convert.nothing_flash_until.is_some_and(|t| t > Instant::now());
    if app.convert.files.is_empty() {
        let sc: f32 = if app.drag_hovering { 1.015 } else { 1.0 };
        if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(body.cx(), body.cy(), sc, sc); }
        canvas.fill_rrect(body, 14.0, if app.drag_hovering { theme::FILL_2 } else { theme::FILL_1 });
        canvas.stroke_rrect_dashed(body.inset(0.75, 0.75), 14.0, 1.5, if app.drag_hovering { theme::LABEL_2 } else { theme::FILL_3 });
        canvas.draw_icon(IconId::UploadSimple, IconWeight::Bold, body.cx(), body.cy() - 22.0, 22.0, if app.drag_hovering { theme::LABEL } else { theme::LABEL_3 });
        canvas.draw_text(
            if app.drag_hovering { "Release to convert" } else { "Drag images, audio, video, documents or spreadsheets here" },
            Rect::new(body.x + 16.0, body.cy() - 4.0, body.w - 32.0, 18.0),
            theme::heading_body(design).weight(400),
            theme::LABEL_2,
            Align::Center,
            VAlign::Middle,
        );
        draw_paste_hint(canvas, ui, "cv:paste", body.cx(), body.cy() + 18.0, nothing, design);
        if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
        return;
    }

    let kind = common_kind(&app.convert.files).map(|s| s.to_string());
    let target = app.convert.target.clone();
    let results = app.convert.results.as_ref();
    let bottom_h = if results.is_some() { 34.0 } else { 64.0 };
    let list_r = Rect::new(body.x, body.y, body.w, (body.h - bottom_h - 8.0).max(40.0));

    canvas.fill_rrect(list_r, theme::RADIUS_MD, theme::FILL_1);
    let row_h = 32.0;
    let max_scroll = (app.convert.files.len() as f32 * row_h - list_r.h).max(0.0);
    app.convert.scroll_y = app.convert.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("convert-list", list_r, max_scroll, false);

    let mut pending_count = 0usize;
    canvas.with_clip(list_r, |c| {
        for (i, f) in app.convert.files.iter().enumerate() {
            let skipped = target.as_deref().is_some_and(|t| same_format(&f.ext, t));
            if !skipped { pending_count += 1; }
            let ry = list_r.y + i as f32 * row_h - app.convert.scroll_y;
            if ry + row_h < list_r.y || ry > list_r.bottom() { continue; }
            let rr = Rect::new(list_r.x, ry, list_r.w, row_h);
            if i + 1 < app.convert.files.len() {
                c.fill_rect(Rect::new(rr.x + 12.0, rr.bottom() - 1.0, rr.w - 24.0, 1.0), theme::SEPARATOR);
            }
            c.draw_icon(convert_kind_icon(&f.kind), IconWeight::Duotone, rr.x + 19.5, rr.cy(), 15.0, if skipped { theme::LABEL_4 } else { theme::LABEL_2 });
            let right_w = if skipped { 170.0 } else { 80.0 };
            c.draw_text(&f.name, Rect::new(rr.x + 36.0, rr.y, (rr.w - 48.0 - right_w).max(20.0), rr.h), theme::footnote(design), if skipped { theme::LABEL_3 } else { theme::LABEL }, Align::Left, VAlign::Middle);
            if skipped {
                let s = format!("already {}", target.as_deref().unwrap_or("").to_uppercase());
                c.draw_text(&s, Rect::new(rr.right() - 165.0, rr.y, 82.0, rr.h), theme::caption(design), theme::LABEL_4, Align::Right, VAlign::Middle);
            }
            c.draw_text(&format::format_bytes(f.size as f64, 1), Rect::new(rr.right() - 80.0, rr.y, 52.0, rr.h), theme::caption(design).tabular(), theme::LABEL_3, Align::Right, VAlign::Middle);

            // Status slot
            let sx = rr.right() - 18.0;
            if app.convert.busy && !skipped {
                c.push_rotate_around(sx, rr.cy(), app.ui.anim_time * 360.0);
                c.draw_icon(IconId::Sparkle, IconWeight::Fill, sx, rr.cy(), 12.0, theme::LABEL_3);
                c.pop_transform();
            } else if let Some(res_list) = results {
                if let Some(res) = res_list.iter().find(|r| r.input == f.path) {
                    if res.error.is_some() {
                        c.draw_icon(IconId::WarningCircle, IconWeight::Fill, sx, rr.cy(), 14.0, theme::RED);
                    } else if res.output.is_some() {
                        c.draw_icon(IconId::CheckCircle, IconWeight::Fill, sx, rr.cy(), 14.0, theme::GREEN);
                    }
                }
            }
        }
    });

    // Bottom bar
    let bar_y = list_r.bottom() + 8.0;
    if let Some(res_list) = results.cloned() {
        let done: Vec<_> = res_list.iter().filter(|r| r.output.is_some()).collect();
        let failed: Vec<_> = res_list.iter().filter(|r| r.error.is_some()).collect();
        let mut msg = if done.is_empty() {
            String::new()
        } else if done.len() == 1 {
            "1 file converted".into()
        } else {
            format!("{} files converted", done.len())
        };
        if !failed.is_empty() {
            let err0 = failed[0].error.as_deref().unwrap_or("");
            if !msg.is_empty() { msg.push_str(" · "); }
            msg.push_str(&format!("{} failed – {err0}", failed.len()));
        }
        let mut rx = body.right();
        let new_w = widgets::measure_button(canvas, "New", false, design);
        rx -= new_w;
        widgets::draw_button(canvas, ui, "cv:new", Rect::new(rx, bar_y, new_w, 28.0), "New", None, false, false, design, Action::ConvertReset);
        if let Some(first_out) = done.first().and_then(|d| d.output.clone()) {
            let sw = widgets::measure_button(canvas, "Show", true, design);
            rx -= sw + 6.0;
            widgets::draw_button(canvas, ui, "cv:show", Rect::new(rx, bar_y, sw, 28.0), "Show", Some(IconId::FolderOpen), false, false, design, Action::ConvertReveal(first_out));
        }
        let col = if !failed.is_empty() && done.is_empty() { theme::RED } else { theme::LABEL_2 };
        canvas.draw_text(&msg, Rect::new(body.x, bar_y, (rx - body.x - 8.0).max(20.0), 28.0), theme::footnote(design), col, Align::Left, VAlign::Middle);
    } else {
        let needs_ffmpeg = matches!(kind.as_deref(), Some("audio" | "video"));
        if let Some(ref k) = kind {
            if needs_ffmpeg && !app.convert.ffmpeg {
                canvas.draw_text(
                    "Audio/video needs ffmpeg: winget install Gyan.FFmpeg",
                    Rect::new(body.x, bar_y, body.w, 24.0),
                    theme::caption(design),
                    theme::LABEL_3,
                    Align::Left,
                    VAlign::Middle,
                );
            } else {
                canvas.draw_icon(IconId::ArrowsLeftRight, IconWeight::Bold, body.x + 7.0, bar_y + 12.0, 13.0, theme::LABEL_3);
                let mut px = body.x + 22.0;
                for &fmt in targets_for(k) {
                    let lbl = fmt.to_uppercase();
                    let st = theme::caption(design).weight(600);
                    let (tw, _) = canvas.measure_text(&lbl, st, 80.0);
                    let pw = (tw + 20.0).ceil();
                    let pr = Rect::new(px, bar_y, pw, 24.0);
                    let active = target.as_deref() == Some(fmt);
                    let id = format!("cv:t:{fmt}");
                    canvas.fill_rrect(pr, 12.0, if active { theme::LABEL } else if ui.is_hovered(&id) { theme::FILL_2 } else { Color::TRANSPARENT });
                    canvas.draw_text(&lbl, pr, st, if active { theme::NOTCH } else { theme::LABEL_2 }, Align::Center, VAlign::Middle);
                    ui.click(id, pr, Action::ConvertTarget(fmt.into()));
                    px += pw + 4.0;
                }
            }
        } else {
            canvas.draw_text(
                "Mixed or unknown file types – please one kind at a time.",
                Rect::new(body.x, bar_y, body.w, 24.0),
                theme::caption(design),
                theme::LABEL_3,
                Align::Left,
                VAlign::Middle,
            );
        }

        // Controls row
        let cy = bar_y + 32.0;
        if kind.as_deref() == Some("image") {
            let opts = [
                ("Original", Action::ConvertSize(0)),
                ("2048", Action::ConvertSize(2048)),
                ("1024", Action::ConvertSize(1024)),
                ("512", Action::ConvertSize(512)),
            ];
            let idx = match app.convert.size { 2048 => 1, 1024 => 2, 512 => 3, _ => 0 };
            widgets::draw_segmented(canvas, ui, "convert-size", body.x, cy + 2.0, &opts, idx, true, design);
        }
        let go_lbl = if app.convert.busy {
            "Converting …".to_string()
        } else if pending_count > 1 {
            format!("Convert {pending_count}")
        } else {
            "Convert".to_string()
        };
        let go_w = widgets::measure_button(canvas, &go_lbl, false, design);
        let can_go = target.is_some() && !app.convert.busy && pending_count > 0 && !(needs_ffmpeg && !app.convert.ffmpeg);
        let clr_r = Rect::new(body.right() - go_w - 34.0, cy, 28.0, 28.0);

        let show_q = target.as_deref() == Some("jpg")
            || (needs_ffmpeg && !matches!(target.as_deref(), Some("wav" | "flac")));
        if show_q {
            let qx = if kind.as_deref() == Some("image") { body.x + 228.0 } else { body.x };
            let avail = (clr_r.x - 8.0 - qx).max(96.0);
            let sl_w = (avail - 78.0).clamp(36.0, 80.0);
            canvas.draw_text("Quality", Rect::new(qx, cy, 42.0, 28.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
            widgets::draw_slider(canvas, ui, "cv:q", Rect::new(qx + 46.0, cy + 4.0, sl_w, 20.0), app.convert.quality, 30.0, 100.0, 5.0, SliderTarget::ConvertQuality);
            canvas.draw_text(&format!("{}", app.convert.quality.round() as i32), Rect::new(qx + 50.0 + sl_w, cy, 28.0, 28.0), theme::caption(design).tabular(), theme::LABEL_2, Align::Right, VAlign::Middle);
        }

        widgets::draw_header_button(canvas, ui, "cv:clr", clr_r, IconId::X, IconWeight::Bold, false, false, None, "Clear", Action::ConvertClear);
        widgets::draw_button(canvas, ui, "cv:go", Rect::new(body.right() - go_w, cy, go_w, 28.0), &go_lbl, None, true, !can_go, design, Action::ConvertStart);
    }

    if app.drag_hovering {
        canvas.fill_rrect(body, 14.0, Color::rgba(0, 0, 0, 0.70));
        canvas.stroke_rrect_dashed(body.inset(0.75, 0.75), 14.0, 1.5, theme::LABEL_2);
        canvas.draw_text("Release to replace these files", body, theme::body(design), theme::LABEL, Align::Center, VAlign::Middle);
    }
}

pub fn unit_defs(cat: &str) -> &'static [(&'static str, &'static str, f64)] {
    match cat {
        "mass" => &[
            ("mg", "Milligram", 1e-6), ("g", "Gram", 0.001), ("kg", "Kilogram", 1.0),
            ("t", "Tonne", 1000.0), ("oz", "Ounce", 0.028349523125), ("lb", "Pound (lb)", 0.45359237),
        ],
        "temp" => &[("c", "Celsius", 1.0), ("f", "Fahrenheit", 1.0), ("k", "Kelvin", 1.0)],
        "volume" => &[
            ("ml", "Millilitre", 0.001), ("l", "Litre", 1.0), ("m3", "Cubic metre", 1000.0),
            ("tsp", "Teaspoon (US)", 0.00492892), ("cup", "Cup (US)", 0.2365882365),
            ("floz", "fl oz (US)", 0.0295735295625), ("gal", "Gallon (US)", 3.785411784),
        ],
        "speed" => &[
            ("ms", "m/s", 1.0), ("kmh", "km/h", 1.0 / 3.6), ("mph", "mph", 0.44704), ("kn", "Knot", 0.514444),
        ],
        _ => &[
            ("mm", "Millimetre", 0.001), ("cm", "Centimetre", 0.01), ("m", "Metre", 1.0),
            ("km", "Kilometre", 1000.0), ("in", "Inch", 0.0254), ("ft", "Foot", 0.3048),
            ("yd", "Yard", 0.9144), ("mi", "Mile", 1609.344),
        ],
    }
}

pub fn default_unit_pair(cat: &str) -> (&'static str, &'static str) {
    match cat {
        "mass" => ("kg", "lb"),
        "temp" => ("c", "f"),
        "volume" => ("l", "gal"),
        "speed" => ("kmh", "mph"),
        _ => ("cm", "in"),
    }
}

fn convert_unit(cat: &str, from: &str, to: &str, val: f64) -> Option<f64> {
    if !val.is_finite() { return None; }
    if cat == "temp" {
        let c = match from {
            "f" => (val - 32.0) * 5.0 / 9.0,
            "k" => val - 273.15,
            _ => val,
        };
        let out = match to {
            "f" => c * 9.0 / 5.0 + 32.0,
            "k" => c + 273.15,
            _ => c,
        };
        return out.is_finite().then_some(out);
    }
    let defs = unit_defs(cat);
    let f = defs.iter().find(|d| d.0 == from)?.2;
    let t = defs.iter().find(|d| d.0 == to)?.2;
    let out = val * f / t;
    out.is_finite().then_some(out)
}

pub fn parse_unit_number(raw: &str) -> Option<f64> {
    let filtered: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .collect();
    if filtered.is_empty() {
        return None;
    }
    let norm = if filtered.contains('.') {
        filtered.replace(',', "")
    } else if filtered.matches(',').count() > 1 {
        filtered.replace(',', "")
    } else {
        filtered.replacen(',', ".", 1)
    };
    norm.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
mod batch3_convert_tests {
    use super::parse_unit_number;

    #[test]
    fn unit_number_handles_thousands_and_decimal_commas() {
        assert_eq!(parse_unit_number("1,000.5"), Some(1000.5));
        assert_eq!(parse_unit_number("1,234,567.89"), Some(1234567.89));
        assert_eq!(parse_unit_number("12,5"), Some(12.5));
        assert_eq!(parse_unit_number("-3.2"), Some(-3.2));
        assert_eq!(parse_unit_number(""), None);
    }
}

fn draw_units(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, body: Rect, design: crate::state::DesignMode) {
    let cats = [
        ("Length", Action::UnitCategory("length".into())),
        ("Weight", Action::UnitCategory("mass".into())),
        ("Temperature", Action::UnitCategory("temp".into())),
        ("Volume", Action::UnitCategory("volume".into())),
        ("Speed", Action::UnitCategory("speed".into())),
    ];
    let cat_idx = match app.convert.unit_cat.as_str() {
        "mass" => 1, "temp" => 2, "volume" => 3, "speed" => 4, _ => 0,
    };
    widgets::draw_segmented(canvas, ui, "units-cat", body.x, body.y, &cats, cat_idx, true, design);

    let card_y = body.y + 38.0;
    let card_h = 74.0;
    let card_w = (body.w - 48.0) * 0.5;
    let left_r = Rect::new(body.x, card_y, card_w, card_h);
    let right_r = Rect::new(body.right() - card_w, card_y, card_w, card_h);

    // Parse input
    let num_val = parse_unit_number(&app.convert.unit_input.text);
    let res_val = num_val.and_then(|v| convert_unit(&app.convert.unit_cat, &app.convert.unit_from, &app.convert.unit_to, v));
    let res_str = match res_val {
        Some(v) => {
            let abs = v.abs();
            let d = if abs >= 1000.0 { 2 } else if abs >= 1.0 { 4 } else { 6 };
            let s = format::format_number_en(v, d);
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        None => "–".into(),
    };

    let defs = unit_defs(&app.convert.unit_cat);
    let from_lbl = defs.iter().find(|d| d.0 == app.convert.unit_from).map(|d| d.1).unwrap_or("");
    let to_lbl = defs.iter().find(|d| d.0 == app.convert.unit_to).map(|d| d.1).unwrap_or("");

    // Left card (editable)
    canvas.fill_rrect(left_r, theme::RADIUS_MD, theme::FILL_1);
    let val_st = theme::body(design).size(22.0).lh(28.0).weight(600).tracking(-0.02).tabular();
    let in_r = Rect::new(left_r.x + 10.0, left_r.y + 10.0, left_r.w - 20.0, 28.0);
    let focused = ui.focused_input.as_deref() == Some("units:val");
    let txt = app.convert.unit_input.text.clone();
    canvas.with_clip(in_r, |c| {
        c.draw_text(&txt, in_r, val_st, theme::LABEL, Align::Left, VAlign::Middle);
        if focused && ui.caret_blink_on {
            let (cx, _, _) = c.caret_pos(&txt, val_st.no_ellipsis(), 1000.0, app.convert.unit_input.utf16_pos(app.convert.unit_input.cursor));
            c.fill_rect(Rect::new(in_r.x + cx, in_r.y + 3.0, 1.5, 22.0), theme::LABEL);
        }
    });
    ui.input_hit("units:val", in_r, 1);
    widgets::draw_select_trigger(canvas, ui, "un:from", Rect::new(left_r.x + 10.0, left_r.y + 42.0, left_r.w - 20.0, 28.0), from_lbl, design, Action::UnitSelectFromOpen);

    // Swap circle button
    let sw_r = Rect::new(body.cx() - 16.0, card_y + card_h * 0.5 - 16.0, 32.0, 32.0);
    canvas.fill_circle(sw_r.cx(), sw_r.cy(), 16.0, if ui.is_hovered("un:swap") { theme::FILL_3 } else { theme::FILL_2 });
    canvas.draw_icon(IconId::ArrowsLeftRight, IconWeight::Bold, sw_r.cx(), sw_r.cy(), 14.0, theme::LABEL_2);
    ui.click_tip("un:swap", sw_r, Action::UnitSwap, "Swap");

    // Right card (result)
    canvas.fill_rrect(right_r, theme::RADIUS_MD, theme::FILL_1);
    canvas.draw_text(&res_str, Rect::new(right_r.x + 10.0, right_r.y + 10.0, right_r.w - 20.0, 28.0), val_st, theme::LABEL, Align::Left, VAlign::Middle);
    widgets::draw_select_trigger(canvas, ui, "un:to", Rect::new(right_r.x + 10.0, right_r.y + 42.0, right_r.w - 20.0, 28.0), to_lbl, design, Action::UnitSelectToOpen);
}
