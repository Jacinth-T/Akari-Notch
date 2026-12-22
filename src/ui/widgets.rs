//! Shared pixel-faithful controls matching `src/ui/controls.tsx` and `src/notch/header.tsx`.

use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::DesignMode;
use crate::ui::text_edit::TextBuffer;
use crate::ui::theme;
use crate::ui::{Action, ContextMenuPopup, HitKind, HitZone, SelectPopup, SliderTarget, UiFrame};

/// Header circle button (28x28).
pub fn draw_header_button(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    rect: Rect,
    icon: IconId,
    weight: IconWeight,
    active: bool,
    disabled: bool,
    icon_color: Option<Color>,
    tip: &str,
    action: Action,
) {
    let hovered = !disabled && ui.is_hovered(id);
    let scale = if disabled { 1.0 } else { ui.press_scale(id, false) };
    if (scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(rect.cx(), rect.cy(), scale, scale);
    }
    let bg = if active {
        theme::FILL_3
    } else if ui.is_pressed(id) && !disabled {
        theme::FILL_3
    } else if hovered {
        theme::FILL_2
    } else {
        Color::TRANSPARENT
    };
    if bg.a > 0.0 {
        canvas.fill_circle(rect.cx(), rect.cy(), rect.w * 0.5, bg);
    }
    let fg = icon_color.unwrap_or(if active || hovered { theme::LABEL } else { theme::LABEL_3 });
    let fg = if disabled { fg.mul_alpha(0.3) } else { fg };
    canvas.draw_icon(icon, weight, rect.cx(), rect.cy(), 14.0, fg);
    if (scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    if !disabled {
        ui.click_tip(id, rect, action, tip);
    }
}

/// Pill button matching `<Button>` (`h-7`, `rounded-full`).
pub fn draw_button(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    rect: Rect,
    label: &str,
    icon: Option<IconId>,
    primary: bool,
    disabled: bool,
    design: DesignMode,
    action: Action,
) {
    let hovered = !disabled && ui.is_hovered(id);
    let scale = if disabled { 1.0 } else { ui.press_scale(id, false) };
    let op = if disabled { 0.35 } else { 1.0 };
    canvas.push_opacity(op);
    if (scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(rect.cx(), rect.cy(), scale, scale);
    }
    let bg = if primary {
        theme::LABEL
    } else if ui.is_pressed(id) && !disabled {
        theme::FILL_3
    } else if hovered {
        theme::FILL_2.mix(theme::FILL_3, 0.5)
    } else {
        theme::FILL_2
    };
    canvas.fill_rrect(rect, rect.h * 0.5, bg);
    let fg = if primary { theme::NOTCH } else { theme::LABEL };
    let st = theme::footnote(design).weight(500);
    if let Some(ic) = icon {
        let (tw, _) = canvas.measure_text(label, st, rect.w);
        let content_w = 13.0 + 6.0 + tw;
        let sx = rect.cx() - content_w * 0.5;
        canvas.draw_icon(ic, IconWeight::Bold, sx + 6.5, rect.cy(), 13.0, fg);
        canvas.draw_text(
            label,
            Rect::new(sx + 19.0, rect.y, (tw + 4.0).min(rect.w), rect.h),
            st,
            fg,
            Align::Left,
            VAlign::Middle,
        );
    } else {
        canvas.draw_text(label, rect.inset(8.0, 0.0), st, fg, Align::Center, VAlign::Middle);
    }
    if (scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    canvas.pop_opacity();
    if !disabled {
        ui.click(id, rect, action);
    }
}

/// Computes width needed for a pill button.
pub fn measure_button(canvas: &mut Canvas<'_>, label: &str, has_icon: bool, design: DesignMode) -> f32 {
    let st = theme::footnote(design).weight(500);
    let (tw, _) = canvas.measure_text(label, st, 400.0);
    (tw + 24.0 + if has_icon { 19.0 } else { 0.0 }).ceil()
}

/// Segmented control with animated sliding pill (`sm`: h=20, px=8; `md`: h=24, px=12).
pub fn draw_segmented(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    x: f32,
    y: f32,
    options: &[(&str, Action)],
    active_idx: usize,
    small: bool,
    design: DesignMode,
) -> f32 {
    let h_btn = if small { 20.0 } else { 24.0 };
    let pad_x = if small { 8.0 } else { 12.0 };
    let pad = 2.0;
    let st = theme::caption(design).weight(500);

    let mut widths: Vec<f32> = Vec::with_capacity(options.len());
    let mut total_w = pad * 2.0;
    for (lbl, _) in options {
        let (tw, _) = canvas.measure_text(lbl, st, 200.0);
        let bw = (tw + pad_x * 2.0).ceil();
        widths.push(bw);
        total_w += bw;
    }

    let track = Rect::new(x, y, total_w, h_btn + pad * 2.0);
    canvas.fill_rrect(track, track.h * 0.5, theme::FILL_1);

    let mut bx = x + pad;
    let mut active_x = bx;
    let mut active_w = widths.first().copied().unwrap_or(0.0);
    for (i, w) in widths.iter().enumerate() {
        if i == active_idx {
            active_x = bx;
            active_w = *w;
        }
        bx += *w;
    }

    let pill_x = ui.pill_pos(&format!("segx:{id}"), active_x);
    let pill_w = ui.pill_pos(&format!("segw:{id}"), active_w);
    canvas.fill_rrect(Rect::new(pill_x, y + pad, pill_w, h_btn), h_btn * 0.5, theme::FILL_3);

    bx = x + pad;
    for (i, ((lbl, action), w)) in options.iter().zip(widths.iter()).enumerate() {
        let r = Rect::new(bx, y + pad, *w, h_btn);
        let btn_id = format!("seg:{id}:{i}");
        let color = if i == active_idx {
            theme::LABEL
        } else if ui.is_hovered(&btn_id) {
            theme::LABEL_2
        } else {
            theme::LABEL_3
        };
        canvas.draw_text(lbl, r, st, color, Align::Center, VAlign::Middle);
        ui.click(btn_id, r, action.clone());
        bx += *w;
    }
    total_w
}

pub fn measure_segmented(canvas: &mut Canvas<'_>, labels: &[&str], small: bool, design: DesignMode) -> f32 {
    let pad_x = if small { 8.0 } else { 12.0 };
    let st = theme::caption(design).weight(500);
    let mut total = 4.0;
    for lbl in labels {
        let (tw, _) = canvas.measure_text(lbl, st, 200.0);
        total += (tw + pad_x * 2.0).ceil();
    }
    total
}

/// iOS-style switch (`30x18`, knob `14x14`, green when on).
pub fn draw_switch(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    x: f32,
    y: f32,
    checked: bool,
    action: Action,
) {
    let rect = Rect::new(x, y, 30.0, 18.0);
    let t = ui.switch_pos(id, checked).clamp(0.0, 1.0);
    let scale = ui.press_scale(id, false);
    if (scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(rect.cx(), rect.cy(), scale, scale);
    }
    let bg = theme::FILL_3.mix(theme::GREEN, t);
    canvas.fill_rrect(rect, 9.0, bg);
    let knob_x = x + 2.0 + 12.0 * t;
    canvas.fill_circle(knob_x + 7.0, y + 9.0, 7.0, Color::WHITE);
    if (scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    ui.click(id, rect, action);
}

/// Group header (`mb-1 px-3 font-heading text-caption uppercase text-label-3`).
pub fn draw_group_title(canvas: &mut Canvas<'_>, x: f32, y: f32, w: f32, title: &str, design: DesignMode) {
    let upper = title.to_uppercase();
    canvas.draw_text(
        &upper,
        Rect::new(x + 12.0, y, (w - 24.0).max(0.0), 14.0),
        theme::heading_caption(design),
        theme::LABEL_3,
        Align::Left,
        VAlign::Middle,
    );
}

pub fn draw_group_card(canvas: &mut Canvas<'_>, rect: Rect) {
    canvas.fill_rrect(rect, theme::RADIUS_MD, theme::FILL_1);
}

pub fn draw_row_labels(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    right_reserved: f32,
    label: &str,
    hint: Option<&str>,
    design: DesignMode,
) {
    let lw = (rect.w - 24.0 - right_reserved).max(0.0);
    if let Some(h) = hint {
        let wrap_hint = rect.h >= 54.0;
        let top_y = if wrap_hint { rect.y + 7.0 } else { rect.y + 6.0 };
        canvas.draw_text(
            label,
            Rect::new(rect.x + 12.0, top_y, lw, 18.0),
            theme::body(design),
            theme::LABEL,
            Align::Left,
            VAlign::Middle,
        );
        let h_st = if wrap_hint { theme::caption(design).wrap() } else { theme::caption(design) };
        let h_h = if wrap_hint { (rect.h - 28.0).max(24.0) } else { 14.0 };
        canvas.draw_text(
            h,
            Rect::new(rect.x + 12.0, top_y + 17.0, lw, h_h),
            h_st,
            theme::LABEL_3,
            Align::Left,
            if wrap_hint { VAlign::Top } else { VAlign::Middle },
        );
    } else {
        canvas.draw_text(
            label,
            Rect::new(rect.x + 12.0, rect.y, lw, rect.h),
            theme::body(design),
            theme::LABEL,
            Align::Left,
            VAlign::Middle,
        );
    }
}

/// TextField (`h-7`, `rounded-[8px]`, `bg-fill-2`), optional secret eye toggle.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_field(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    input_id: &str,
    rect: Rect,
    buf: &mut TextBuffer,
    placeholder: &str,
    secret: bool,
    revealed: bool,
    design: DesignMode,
    layer: u8,
) {
    let focused = ui.focused_input.as_deref() == Some(input_id);
    canvas.fill_rrect(rect, theme::RADIUS_SM, if focused { theme::FILL_3 } else { theme::FILL_2 });
    let show_eye = secret && !buf.text.is_empty();
    let pad_r = if show_eye { 24.0 } else { 8.0 };
    let text_rect = Rect::new(rect.x + 8.0, rect.y, (rect.w - 8.0 - pad_r).max(4.0), rect.h);
    let st = theme::footnote(design).no_ellipsis();

    let masked = secret && !revealed;
    let display = buf.display_text(masked);
    let cursor_u16 = if masked { buf.cursor as u32 } else { buf.utf16_pos(buf.cursor) };
    let sel_u16 = if focused && buf.has_selection() {
        let (sa, sb) = buf.selection_range();
        Some(if masked {
            (sa as u32, sb as u32)
        } else {
            (buf.utf16_pos(sa), buf.utf16_pos(sb))
        })
    } else {
        None
    };
    // Keep caret inside horizontal scroll viewport.
    let (cx_raw, _, _) = canvas.caret_pos(&display, st, 10_000.0, cursor_u16);
    if cx_raw - buf.scroll_x > text_rect.w - 2.0 {
        buf.scroll_x = cx_raw - text_rect.w + 4.0;
    } else if cx_raw - buf.scroll_x < 0.0 {
        buf.scroll_x = (cx_raw - 4.0).max(0.0);
    }

    canvas.with_clip(text_rect, |c| {
        if display.is_empty() {
            c.draw_text(placeholder, text_rect, st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            if let Some((sa_u16, sb_u16)) = sel_u16 {
                let (xa, _, _) = c.caret_pos(&display, st, 10_000.0, sa_u16);
                let (xb, _, _) = c.caret_pos(&display, st, 10_000.0, sb_u16);
                c.fill_rect(
                    Rect::new(text_rect.x + xa - buf.scroll_x, text_rect.y + 5.0, (xb - xa).max(2.0), text_rect.h - 10.0),
                    theme::LINK.with_alpha(0.35),
                );
            }
            c.draw_text(
                &display,
                Rect::new(text_rect.x - buf.scroll_x, text_rect.y, 10_000.0, text_rect.h),
                st,
                theme::LABEL,
                Align::Left,
                VAlign::Middle,
            );
        }
        if focused && ui.caret_blink_on {
            let cx = text_rect.x + cx_raw - buf.scroll_x;
            c.fill_rect(Rect::new(cx, text_rect.y + 6.0, 1.5, text_rect.h - 12.0), theme::LABEL);
        }
    });

    ui.input_hit(input_id, Rect::new(rect.x, rect.y, rect.w - if show_eye { 22.0 } else { 0.0 }, rect.h), layer);

    if show_eye {
        let eye_r = Rect::new(rect.right() - 22.0, rect.y + 4.0, 18.0, rect.h - 8.0);
        let eye_id = format!("eye:{input_id}");
        let fg = if ui.is_hovered(&eye_id) { theme::LABEL_2 } else { theme::LABEL_3 };
        canvas.draw_icon(
            if revealed { IconId::EyeSlash } else { IconId::Eye },
            IconWeight::Bold,
            eye_r.cx(),
            eye_r.cy(),
            13.0,
            fg,
        );
        ui.click_layer(eye_id, eye_r, Action::ToggleFieldEye(input_id.to_string()), layer);
    }
}

/// Progress meter (`height` default 6, animated width).
pub fn draw_meter(canvas: &mut Canvas<'_>, rect: Rect, percent: f32, color: Option<Color>) {
    let p = (percent / 100.0).clamp(0.0, 1.0);
    canvas.fill_rrect(rect, rect.h * 0.5, theme::FILL_2);
    if p > 0.001 {
        let col = color.unwrap_or_else(|| theme::meter_color(percent));
        canvas.fill_rrect(Rect::new(rect.x, rect.y, (rect.w * p).max(rect.h), rect.h), rect.h * 0.5, col);
    }
}

/// Centered empty state (`icon 22 duotone`, heading body, caption, optional action button).
#[allow(clippy::too_many_arguments)]
pub fn draw_empty(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    rect: Rect,
    icon: IconId,
    title: &str,
    text: Option<&str>,
    action: Option<(&str, Option<IconId>, bool, Action)>,
    design: DesignMode,
) {
    let has_text = text.is_some();
    let has_btn = action.is_some();
    let mut h = 22.0 + 8.0 + 18.0;
    if has_text { h += 4.0 + 30.0; }
    if has_btn { h += 12.0 + 28.0; }
    let mut y = rect.cy() - h * 0.5 - 4.0;

    canvas.draw_icon(icon, IconWeight::Duotone, rect.cx(), y + 11.0, 22.0, theme::LABEL_3);
    y += 28.0;
    canvas.draw_text(
        title,
        Rect::new(rect.x + 24.0, y, (rect.w - 48.0).max(0.0), 18.0),
        theme::heading_body(design),
        theme::LABEL_2,
        Align::Center,
        VAlign::Middle,
    );
    y += 22.0;
    if let Some(t) = text {
        canvas.draw_text(
            t,
            Rect::new(rect.cx() - 144.0, y, 288.0, 32.0),
            theme::caption(design).wrap(),
            theme::LABEL_3,
            Align::Center,
            VAlign::Top,
        );
        y += 34.0;
    }
    if let Some((lbl, ic, primary, act)) = action {
        y += 8.0;
        let bw = measure_button(canvas, lbl, ic.is_some(), design);
        draw_button(
            canvas,
            ui,
            &format!("empty:{title}"),
            Rect::new(rect.cx() - bw * 0.5, y, bw, 28.0),
            lbl,
            ic,
            primary,
            false,
            design,
            act,
        );
    }
}

/// Presentation-mode redacted bars (`lines` count).
pub fn draw_redacted(canvas: &mut Canvas<'_>, rect: Rect, lines: usize) {
    let mut y = rect.y;
    for i in 0..lines {
        let w = if lines > 1 && i == lines - 1 { rect.w * 0.55 } else { rect.w };
        canvas.fill_rrect(Rect::new(rect.x, y, w, 8.0), 4.0, theme::FILL_2);
        y += 14.0;
    }
}

/// Standard slider (`h-5`, track `h-1`, white thumb `14x14`).
#[allow(clippy::too_many_arguments)]
pub fn draw_slider(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    rect: Rect,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    target: SliderTarget,
) {
    let ratio = ((value - min) / (max - min).max(0.0001)).clamp(0.0, 1.0);
    let track = Rect::new(rect.x, rect.cy() - 2.0, rect.w, 4.0);
    canvas.fill_rrect(track, 2.0, theme::FILL_2);
    if ratio > 0.001 {
        canvas.fill_rrect(Rect::new(track.x, track.y, track.w * ratio, 4.0), 2.0, theme::LABEL_2);
    }
    let tx = track.x + track.w * ratio;
    canvas.draw_rrect_shadow(Rect::new(tx - 7.0, rect.cy() - 7.0, 14.0, 14.0), 7.0, 1.0, 2.0, Color::rgba(0, 0, 0, 0.5));
    canvas.fill_circle(tx, rect.cy(), 7.0, Color::WHITE);
    ui.push_hit(HitZone {
        id: id.to_string(),
        rect,
        kind: HitKind::Slider { id: id.to_string(), rect, min, max, step, on_change: target },
        cursor: crate::ui::CursorKind::Pointer,
        tooltip: None,
        interactive: true,
        layer: 1,
    });
}

/// Pulsing loading skeleton placeholder.
pub fn draw_skeleton(canvas: &mut Canvas<'_>, rect: Rect, t: f32) {
    let pulse = 0.7 + 0.3 * (t * 2.4).sin();
    canvas.fill_rrect(rect, theme::RADIUS_SM, theme::FILL_1.mul_alpha(pulse));
}

/// Select trigger (`h-7`, `rounded-[8px]`, `bg-fill-2`, label + CaretUpDown).
pub fn draw_select_trigger(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    id: &str,
    rect: Rect,
    label: &str,
    design: DesignMode,
    action: Action,
) {
    let scale = ui.press_scale(id, false);
    if (scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(rect.cx(), rect.cy(), scale, scale);
    }
    let bg = if ui.is_hovered(id) { theme::FILL_2.mix(theme::FILL_3, 0.5) } else { theme::FILL_2 };
    canvas.fill_rrect(rect, theme::RADIUS_SM, bg);
    canvas.draw_text(
        label,
        Rect::new(rect.x + 8.0, rect.y, (rect.w - 26.0).max(0.0), rect.h),
        theme::footnote(design),
        theme::LABEL,
        Align::Left,
        VAlign::Middle,
    );
    canvas.draw_icon(IconId::CaretUpDown, IconWeight::Bold, rect.right() - 12.0, rect.cy(), 11.0, theme::LABEL_3);
    if (scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    ui.click(id, rect, action);
}

/// Floating Select popover menu (auto-flips up if near bottom).
pub fn draw_select_popup(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    popup: &SelectPopup,
    design: DesignMode,
    bounds: Rect,
) {
    let row_h = 28.0;
    let wanted = (popup.options.len() as f32 * row_h + 8.0).min(160.0);
    let below = (bounds.bottom() - 8.0) - popup.anchor.bottom() - 4.0;
    let above = popup.anchor.y - (bounds.y + 8.0) - 4.0;
    let up = below < wanted && above > below;
    let room = if up { above } else { below };
    let h = wanted.min(room).max(36.0);
    let y = if up { popup.anchor.y - h - 4.0 } else { popup.anchor.bottom() + 4.0 };
    let rect = Rect::new(popup.anchor.x, y, popup.anchor.w, h);

    // Click-outside catcher beneath menu
    ui.click_layer_cursor("popup-backdrop", Rect::new(0.0, 0.0, canvas.w, canvas.h), Action::ClosePopup, crate::ui::CursorKind::Default, 2);

    canvas.draw_rrect_shadow(rect, 10.0, 10.0, 14.0, Color::rgba(0, 0, 0, 0.6));
    canvas.fill_rrect(rect, 10.0, theme::ELEVATED);
    canvas.stroke_rrect(rect, 10.0, 1.0, theme::SEPARATOR);

    let inner = rect.inset(4.0, 4.0);
    let max_scroll = (popup.options.len() as f32 * row_h - inner.h).max(0.0);
    ui.scroll_area("select-popup", rect, max_scroll, false);

    ui.push_clip(inner);
    canvas.with_clip(inner, |c| {
        for (i, opt) in popup.options.iter().enumerate() {
            let ry = inner.y + i as f32 * row_h - popup.scroll;
            if ry + row_h < inner.y || ry > inner.bottom() {
                continue;
            }
            let rr = Rect::new(inner.x, ry, inner.w, row_h);
            let item_id = format!("sel:{}:{i}", popup.id);
            if ui.is_hovered(&item_id) {
                c.fill_rrect(rr, 6.0, theme::FILL_2);
            }
            let fg = if opt.selected { theme::LABEL } else { theme::LABEL_2 };
            let tx = if let Some(ic) = opt.icon {
                c.draw_icon(ic, IconWeight::Bold, rr.x + 12.0, rr.cy(), 13.0, fg);
                rr.x + 26.0
            } else {
                rr.x + 8.0
            };
            c.draw_text(
                &opt.label,
                Rect::new(tx, rr.y, (rr.right() - tx - 8.0).max(0.0), rr.h),
                theme::footnote(design),
                fg,
                Align::Left,
                VAlign::Middle,
            );
            ui.click_layer(item_id, rr, opt.action.clone(), 3);
        }
    });
    ui.pop_clip();
}

/// Floating context menu (Launchpad right-click).
pub fn draw_context_menu(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    menu: &ContextMenuPopup,
    design: DesignMode,
    bounds: Rect,
) {
    let row_h = 28.0;
    let w = 172.0;
    let mut h = 8.0;
    for item in &menu.items {
        if item.divider_before { h += 9.0; }
        h += row_h;
    }
    let min_x = bounds.x + 8.0;
    let max_x = (bounds.right() - w - 8.0).max(min_x);
    let min_y = bounds.y + 8.0;
    let max_y = (bounds.bottom() - h - 8.0).max(min_y);
    let rect = Rect::new(menu.x.clamp(min_x, max_x), menu.y.clamp(min_y, max_y), w, h);

    ui.click_layer_cursor("ctx-backdrop", Rect::new(0.0, 0.0, canvas.w, canvas.h), Action::ClosePopup, crate::ui::CursorKind::Default, 2);

    canvas.draw_rrect_shadow(rect, 10.0, 10.0, 14.0, Color::rgba(0, 0, 0, 0.6));
    canvas.fill_rrect(rect, 10.0, theme::ELEVATED);
    canvas.stroke_rrect(rect, 10.0, 1.0, theme::SEPARATOR);

    let mut y = rect.y + 4.0;
    for (i, item) in menu.items.iter().enumerate() {
        if item.divider_before {
            canvas.fill_rect(Rect::new(rect.x + 6.0, y + 4.0, w - 12.0, 1.0), theme::SEPARATOR);
            y += 9.0;
        }
        let rr = Rect::new(rect.x + 4.0, y, w - 8.0, row_h);
        let id = format!("ctx:{i}");
        let hovered = ui.is_hovered(&id);
        if hovered {
            canvas.fill_rrect(rr, 6.0, theme::FILL_2);
        }
        let fg = if item.danger {
            theme::RED
        } else if hovered {
            theme::LABEL
        } else {
            theme::LABEL_2
        };
        canvas.draw_icon(item.icon, IconWeight::Bold, rr.x + 14.0, rr.cy(), 13.0, fg);
        canvas.draw_text(
            &item.label,
            Rect::new(rr.x + 28.0, rr.y, rr.w - 36.0, rr.h),
            theme::footnote(design),
            fg,
            Align::Left,
            VAlign::Middle,
        );
        ui.click_layer(id, rr, item.action.clone(), 3);
        y += row_h;
    }
}
