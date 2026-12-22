use std::time::Instant;

use crate::app::App;
use crate::app_types::MergedApp;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::ui::theme;
use crate::ui::{Action, UiFrame};

pub const MAX_RESULTS: usize = 8;
pub const ITEM_HEIGHT: f32 = 34.0;
pub const HEADER_HEIGHT: f32 = 24.0;

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);

    // Search bar + Add app button
    let add_w = 88.0;
    let search_r = Rect::new(body.x, body.y, (body.w - add_w - 6.0).max(80.0), 34.0);
    canvas.fill_rrect(search_r, theme::RADIUS_MD, theme::FILL_1);
    canvas.draw_icon(IconId::MagnifyingGlass, IconWeight::Bold, search_r.x + 19.5, search_r.cy(), 15.0, theme::LABEL_3);

    let q_txt = app.apps.query.text.clone();
    let has_q = !q_txt.is_empty();
    let in_r = Rect::new(search_r.x + 36.0, search_r.y, (search_r.w - if has_q { 64.0 } else { 44.0 }).max(20.0), search_r.h);
    let st = theme::body(design).no_ellipsis();
    let focused = ui.focused_input.as_deref() == Some("apps:q");
    canvas.with_clip(in_r, |c| {
        if q_txt.is_empty() {
            c.draw_text("Search apps …", in_r, st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            c.draw_text(&q_txt, in_r, st, theme::LABEL, Align::Left, VAlign::Middle);
        }
        if focused && ui.caret_blink_on {
            let (cx, _, _) = c.caret_pos(&q_txt, st, 1000.0, app.apps.query.utf16_pos(app.apps.query.cursor));
            c.fill_rect(Rect::new(in_r.x + cx, in_r.y + 8.0, 1.5, 18.0), theme::LABEL);
        }
    });
    ui.input_hit("apps:q", Rect::new(search_r.x, search_r.y, search_r.w - if has_q { 28.0 } else { 0.0 }, search_r.h), 1);

    if has_q {
        let cr = Rect::new(search_r.right() - 28.0, search_r.cy() - 10.0, 20.0, 20.0);
        canvas.draw_icon(IconId::X, IconWeight::Bold, cr.cx(), cr.cy(), 12.0, if ui.is_hovered("ap:clr") { theme::LABEL } else { theme::LABEL_3 });
        ui.click_tip("ap:clr", cr, Action::AppsClearQuery, "Clear");
    }

    // Add app button
    let add_r = Rect::new(search_r.right() + 6.0, body.y, add_w, 34.0);
    let add_sc = if app.apps.picking { 1.0 } else { ui.press_scale("ap:add", false) };
    canvas.push_opacity(if app.apps.picking { 0.5 } else { 1.0 });
    if (add_sc - 1.0).abs() > 0.001 { canvas.push_scale_around(add_r.cx(), add_r.cy(), add_sc, add_sc); }
    canvas.fill_rrect(add_r, theme::RADIUS_MD, if ui.is_hovered("ap:add") { theme::FILL_2 } else { theme::FILL_1 });
    let fg = if ui.is_hovered("ap:add") { theme::LABEL } else { theme::LABEL_2 };
    canvas.draw_icon(IconId::Plus, IconWeight::Bold, add_r.x + 17.0, add_r.cy(), 14.0, fg);
    canvas.draw_text("Add app", Rect::new(add_r.x + 28.0, add_r.y, add_r.w - 34.0, add_r.h), theme::footnote(design).weight(500), fg, Align::Left, VAlign::Middle);
    if (add_sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
    canvas.pop_opacity();
    if !app.apps.picking {
        ui.click_tip("ap:add", add_r, Action::AppsAdd, "Add app");
    }

    let mut top_y = search_r.bottom() + 6.0;
    if let Some((msg, until)) = &app.apps.notice {
        if *until > Instant::now() {
            let nr = Rect::new(body.x, top_y, body.w, 22.0);
            canvas.fill_rrect(nr, theme::RADIUS_SM, theme::FILL_1);
            canvas.draw_text(msg, Rect::new(nr.x + 10.0, nr.y, nr.w - 32.0, nr.h), theme::caption(design), theme::RED, Align::Left, VAlign::Middle);
            let xr = Rect::new(nr.right() - 22.0, nr.cy() - 8.0, 16.0, 16.0);
            canvas.draw_icon(IconId::X, IconWeight::Bold, xr.cx(), xr.cy(), 11.0, theme::LABEL_3);
            ui.click("ap:nclr", xr, Action::DismissNotice);
            top_y += 28.0;
        }
    }

    let list_r = Rect::new(body.x, top_y, body.w, (body.bottom() - top_y).max(20.0));
    let (sections, all) = app.apps_sections();
    if all.is_empty() {
        canvas.draw_text("No apps found", list_r, theme::heading_footnote(design).weight(400), theme::LABEL_3, Align::Center, VAlign::Middle);
        return;
    }

    let selected_idx = app.apps.selected_idx.min(all.len().saturating_sub(1));
    let mut total_h = 0.0;
    for (title, rows) in &sections {
        if title.is_some() { total_h += HEADER_HEIGHT; }
        total_h += rows.len() as f32 * ITEM_HEIGHT;
    }
    let max_scroll = (total_h - list_r.h).max(0.0);
    app.apps.scroll_y = app.apps.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("apps-list", list_r, max_scroll, false);

    let mut global_idx = 0usize;
    let mut y = list_r.y - app.apps.scroll_y;
    let pinned = app.persisted.apps_pinned.clone();
    let mut visible_ids = Vec::new();

    ui.push_clip(list_r);
    canvas.with_clip(list_r, |c| {
        for (title, rows) in &sections {
            if let Some(t) = title {
                if y + HEADER_HEIGHT >= list_r.y && y <= list_r.bottom() {
                    c.draw_text(&t.to_uppercase(), Rect::new(list_r.x + 10.0, y, list_r.w - 20.0, HEADER_HEIGHT), theme::heading_caption(design).weight(600), theme::LABEL_3, Align::Left, VAlign::Middle);
                }
                y += HEADER_HEIGHT;
            }
            for item in rows {
                let idx = global_idx;
                global_idx += 1;
                let rr = Rect::new(list_r.x, y, list_r.w, 32.0);
                if y + 32.0 >= list_r.y && y <= list_r.bottom() {
                    visible_ids.push(item.id.clone());
                    let is_sel = idx == selected_idx;
                    let is_pin = pinned.contains(&item.id);
                    if is_sel {
                        c.fill_rrect(rr, theme::RADIUS_SM, theme::FILL_2);
                    }
                    let hovered = ui.hovered_in_rect(rr);
                    draw_app_row(c, ui, app, item, rr, is_sel, is_pin, hovered, design);
                }
                y += ITEM_HEIGHT;
            }
        }
        // Subtle bottom fade when more rows lie below so the last icon isn't harshly sliced above the dock.
        if app.apps.scroll_y < max_scroll - 0.5 {
            let fade_h = 18.0_f32.min(list_r.h);
            let fade_r = Rect::new(list_r.x, list_r.bottom() - fade_h, list_r.w, fade_h);
            c.fill_linear_gradient_rect(
                fade_r,
                true,
                &[(0.0, theme::NOTCH.with_alpha(0.0)), (1.0, theme::NOTCH)],
                0.0,
            );
        }
    });
    ui.pop_clip();
    app.ensure_app_icons(&visible_ids);
}

#[allow(clippy::too_many_arguments)]
fn draw_app_row(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    app: &App,
    item: &MergedApp,
    rr: Rect,
    is_sel: bool,
    is_pin: bool,
    hovered: bool,
    design: crate::state::DesignMode,
) {
    let content_op = if item.available { 1.0 } else { 0.5 };
    canvas.push_opacity(content_op);
    let ic_r = Rect::new(rr.x + 10.0, rr.cy() - 12.0, 24.0, 24.0);
    if let Some(Some(url)) = app.apps.icons.get(&item.id) {
        if canvas.draw_data_url_contain(url, ic_r, 6.0, 1.0) {
        } else {
            draw_letter_icon(canvas, ic_r, &item.name, design);
        }
    } else {
        draw_letter_icon(canvas, ic_r, &item.name, design);
    }

    let right_pad = if item.is_added { 64.0 } else { 38.0 };
    let name_col = if is_sel || hovered { theme::LABEL } else { theme::LABEL_2 };
    let badge_w = if !item.available { 78.0 } else { 0.0 };
    let max_name_w = (rr.w - 44.0 - right_pad - badge_w).max(20.0);
    let (nw, _) = canvas.measure_text(&item.name, theme::body(design), max_name_w);
    let drawn_w = nw.min(max_name_w);
    canvas.draw_text(&item.name, Rect::new(ic_r.right() + 10.0, rr.y, drawn_w + 2.0, rr.h), theme::body(design), name_col, Align::Left, VAlign::Middle);

    if !item.available {
        let br = Rect::new(ic_r.right() + 18.0 + drawn_w, rr.cy() - 8.0, 72.0, 16.0);
        canvas.fill_rrect(br, 4.0, theme::FILL_2);
        canvas.draw_text("Not available", br, theme::caption(design).size(10.0).weight(500), theme::LABEL_3, Align::Center, VAlign::Middle);
    }
    canvas.pop_opacity();

    ui.click(format!("ap:row:{}", item.id), Rect::new(rr.x, rr.y, rr.w - right_pad, rr.h), Action::AppsLaunch(item.id.clone()));

    // Action icons (right)
    let pin_r = Rect::new(rr.right() - 34.0, rr.cy() - 12.0, 24.0, 24.0);
    if is_pin || is_sel || hovered {
        let fg = if ui.is_hovered(&format!("ap:p:{}", item.id)) { theme::LABEL } else { theme::LABEL_3 };
        canvas.draw_icon(IconId::PushPin, if is_pin { IconWeight::Fill } else { IconWeight::Bold }, pin_r.cx(), pin_r.cy(), 13.0, fg);
        ui.click_tip(format!("ap:p:{}", item.id), pin_r, Action::AppsTogglePin(item.id.clone()), if is_pin { "Unpin" } else { "Pin" });
    }
    if item.is_added && (!item.available || is_sel || hovered) {
        let rm_r = Rect::new(pin_r.x - 26.0, rr.cy() - 12.0, 24.0, 24.0);
        let fg = if ui.is_hovered(&format!("ap:r:{}", item.id)) { theme::RED } else { theme::LABEL_3 };
        canvas.draw_icon(IconId::Trash, IconWeight::Bold, rm_r.cx(), rm_r.cy(), 13.0, fg);
        ui.click_tip(format!("ap:r:{}", item.id), rm_r, Action::AppsRemoveAdded(item.id.clone()), "Remove");
    }
}

fn draw_letter_icon(canvas: &mut Canvas<'_>, rect: Rect, name: &str, design: crate::state::DesignMode) {
    canvas.fill_rrect(rect, 6.0, theme::FILL_2);
    let ch = name.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
    canvas.draw_text(&ch, rect, theme::caption(design).weight(600), theme::LABEL_2, Align::Center, VAlign::Middle);
}
