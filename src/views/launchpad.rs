use std::time::Instant;

use crate::app::App;
use crate::app_types::LpDragState;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::fuzzy::score_app;
use crate::state::LaunchpadEntry;
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, CursorKind, HitKind, HitZone, UiFrame};

pub const GRID_COLS: usize = 5;
pub const TILE_ICON_SIZE: f32 = 56.0;
pub const TILE_ICON_RADIUS: f32 = 12.0;

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);

    let mut top_y = body.y;
    if let Some((msg, until)) = &app.launchpad.notice {
        if *until > Instant::now() {
            let nr = Rect::new(body.x, top_y, body.w, 22.0);
            canvas.fill_rrect(nr, theme::RADIUS_SM, theme::FILL_1);
            canvas.draw_text(msg, Rect::new(nr.x + 10.0, nr.y, nr.w - 32.0, nr.h), theme::caption(design), theme::RED, Align::Left, VAlign::Middle);
            let xr = Rect::new(nr.right() - 22.0, nr.cy() - 8.0, 16.0, 16.0);
            canvas.draw_icon(IconId::X, IconWeight::Bold, xr.cx(), xr.cy(), 11.0, theme::LABEL_3);
            ui.click("lp:nclr", xr, Action::DismissNotice);
            top_y += 28.0;
        }
    }

    let content_r = Rect::new(body.x, top_y, body.w, (body.bottom() - top_y).max(20.0));
    if app.launchpad.form_open {
        draw_entry_form(canvas, ui, app, content_r, design);
        return;
    }

    // Empty area right-click menu
    ui.push_hit(HitZone {
        id: "lp:bg".into(),
        rect: content_r,
        kind: HitKind::RightClick(Action::LpOpenAdd), // triggers empty-area context menu in app.rs
        cursor: CursorKind::Default,
        tooltip: None,
        interactive: false,
        layer: 0,
    });

    if app.persisted.launchpad.is_empty() {
        widgets::draw_empty(
            canvas, ui, content_r, IconId::DotsNine,
            "No apps in Launchpad yet",
            Some("Add programs, shortcuts or web links as large tiles."),
            Some(("Add app", Some(IconId::Plus), true, Action::LpOpenAdd)),
            design,
        );
        return;
    }

    let gap_x = 10.0;
    let gap_y = 12.0;
    let tile_w = (content_r.w - gap_x * (GRID_COLS - 1) as f32) / GRID_COLS as f32;
    let tile_h = 104.0;

    let displayed: Vec<LaunchpadEntry> = if let Some(drag) = &app.launchpad.drag {
        drag.draft_ids
            .iter()
            .filter_map(|id| app.persisted.launchpad.iter().find(|e| &e.id == id).cloned())
            .collect()
    } else {
        app.persisted.launchpad.clone()
    };

    let rows = (displayed.len() + GRID_COLS - 1) / GRID_COLS;
    let total_h = rows as f32 * tile_h + rows.saturating_sub(1) as f32 * gap_y + 12.0;
    let max_scroll = (total_h - content_r.h).max(0.0);
    app.launchpad.scroll_y = app.launchpad.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("lp-grid", content_r, max_scroll, false);

    let dragged_id = app.launchpad.drag.as_ref().filter(|d| d.active).map(|d| d.id.clone());

    ui.push_clip(content_r);
    canvas.with_clip(content_r, |c| {
        for (i, entry) in displayed.iter().enumerate() {
            let col = i % GRID_COLS;
            let row = i / GRID_COLS;
            let tx = content_r.x + col as f32 * (tile_w + gap_x);
            let ty = content_r.y + 4.0 + row as f32 * (tile_h + gap_y) - app.launchpad.scroll_y;
            if ty + tile_h < content_r.y || ty > content_r.bottom() {
                continue;
            }
            let tr = Rect::new(tx, ty, tile_w, tile_h);
            let hidden = dragged_id.as_deref() == Some(entry.id.as_str());
            let hovered = !hidden && ui.hovered_in_rect(tr);
            let unavail = app.launchpad.unavailable_ids.contains(&entry.id);

            if !hidden {
                if hovered {
                    c.fill_rrect(tr, theme::RADIUS_MD, theme::FILL_1);
                }
                draw_tile_content(c, entry, tr, unavail, hovered, design);
            }

            ui.push_hit(HitZone {
                id: format!("lp:t:{}", entry.id),
                rect: tr,
                kind: HitKind::LaunchpadTile(entry.id.clone()),
                cursor: CursorKind::Pointer,
                tooltip: Some(entry.title.clone()),
                interactive: true,
                layer: 1,
            });
        }
    });
    ui.pop_clip();
}

fn draw_tile_content(canvas: &mut Canvas<'_>, entry: &LaunchpadEntry, tr: Rect, unavailable: bool, hovered: bool, design: crate::state::DesignMode) {
    canvas.push_opacity(if unavailable { 0.5 } else { 1.0 });
    let ic_r = Rect::new(tr.cx() - TILE_ICON_SIZE * 0.5, tr.y + 6.0, TILE_ICON_SIZE, TILE_ICON_SIZE);
    if let Some(url) = entry.icon.as_deref() {
        if canvas.draw_data_url_contain(url, ic_r, TILE_ICON_RADIUS, 1.0) {
        } else {
            draw_fallback_letter(canvas, ic_r, &entry.title, design);
        }
    } else {
        draw_fallback_letter(canvas, ic_r, &entry.title, design);
    }
    let lbl_col = if hovered { theme::LABEL } else { theme::LABEL_2 };
    canvas.draw_text(
        &entry.title,
        Rect::new(tr.x + 4.0, ic_r.bottom() + 6.0, tr.w - 8.0, 32.0),
        theme::caption(design).lh(16.0).wrap(),
        lbl_col,
        Align::Center,
        VAlign::Top,
    );
    canvas.pop_opacity();
}

fn draw_fallback_letter(canvas: &mut Canvas<'_>, rect: Rect, title: &str, design: crate::state::DesignMode) {
    canvas.fill_rrect(rect, TILE_ICON_RADIUS, theme::FILL_2);
    let ch = title.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
    canvas.draw_text(&ch, rect, theme::body(design).size(13.0).weight(600), theme::LABEL_2, Align::Center, VAlign::Middle);
}

pub fn draw_drag_ghost(canvas: &mut Canvas<'_>, app: &App, entry: &LaunchpadEntry, drag: &LpDragState) {
    let gx = drag.tile_x + (drag.cur_x - drag.start_x);
    let gy = drag.tile_y + (drag.cur_y - drag.start_y);
    let r = Rect::new(gx, gy, drag.tile_w, drag.tile_h);
    let unavail = app.launchpad.unavailable_ids.contains(&entry.id);
    canvas.push_scale_around(r.cx(), r.cy(), 1.06, 1.06);
    canvas.draw_rrect_shadow(r, 12.0, 10.0, 14.0, Color::rgba(0, 0, 0, 0.6));
    canvas.fill_rrect(r, 12.0, theme::ELEVATED.with_alpha(0.92));
    canvas.stroke_rrect(r, 12.0, 1.0, theme::SEPARATOR);
    draw_tile_content(canvas, entry, r, unavail, true, app.persisted.settings.design);
    canvas.pop_transform();
}

fn draw_entry_form(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect, design: crate::state::DesignMode) {
    let is_edit = app.launchpad.edit_id.is_some();
    canvas.draw_text(
        if is_edit { "Edit app" } else { "Add New App" },
        Rect::new(rect.x, rect.y + 4.0, rect.w, 16.0),
        theme::heading_footnote(design),
        theme::LABEL,
        Align::Left,
        VAlign::Middle,
    );

    let mut y = rect.y + 28.0;
    let lbl_w = 72.0;
    let fw = (rect.w - lbl_w).max(80.0);

    // Title
    canvas.draw_text("Title", Rect::new(rect.x, y, lbl_w, 28.0), theme::footnote(design), theme::LABEL_2, Align::Left, VAlign::Middle);
    widgets::draw_text_field(canvas, ui, "lp:title", Rect::new(rect.x + lbl_w, y, fw, 28.0), &mut app.launchpad.f_title, "Enter app name …", false, true, design, 1);
    y += 38.0;

    // Target + Browse button
    canvas.draw_text("Target", Rect::new(rect.x, y, lbl_w, 28.0), theme::footnote(design), theme::LABEL_2, Align::Left, VAlign::Middle);
    let bw = widgets::measure_button(canvas, "Browse", true, design);
    widgets::draw_text_field(canvas, ui, "lp:target", Rect::new(rect.x + lbl_w, y, (fw - bw - 6.0).max(60.0), 28.0), &mut app.launchpad.f_target, "Path (.exe / .lnk) or https://…", false, true, design, 1);
    widgets::draw_button(canvas, ui, "lp:br-tgt", Rect::new(rect.right() - bw, y, bw, 28.0), "Browse", Some(IconId::FolderOpen), false, app.launchpad.f_picking, design, Action::LpFormBrowseTarget);
    y += 38.0;

    // Icon row
    canvas.draw_text("Icon", Rect::new(rect.x, y, lbl_w, 28.0), theme::footnote(design), theme::LABEL_2, Align::Left, VAlign::Middle);
    let pr = Rect::new(rect.x + lbl_w, y, 28.0, 28.0);
    if let Some(url) = app.launchpad.f_icon.as_deref() {
        if canvas.draw_data_url_contain(url, pr, 7.0, 1.0) {
        } else {
            draw_fallback_letter(canvas, pr, &app.launchpad.f_title.text, design);
        }
    } else {
        canvas.fill_rrect(pr, 7.0, theme::FILL_2);
        let ch = app.launchpad.f_title.text.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
        canvas.draw_text(&ch, pr, theme::caption(design).weight(600), theme::LABEL_3, Align::Center, VAlign::Middle);
    }
    let ic_lbl = if app.launchpad.f_icon.is_some() {
        if app.launchpad.f_icon_label.is_empty() { "Selected" } else { app.launchpad.f_icon_label.as_str() }
    } else {
        "Default letter"
    };
    let bi_w = widgets::measure_button(canvas, "Browse Icon", true, design);
    canvas.draw_text(ic_lbl, Rect::new(pr.right() + 8.0, y, (fw - 36.0 - bi_w - 34.0).max(20.0), 28.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    if app.launchpad.f_icon.is_some() {
        let xr = Rect::new(rect.right() - bi_w - 32.0, y, 28.0, 28.0);
        canvas.fill_circle(xr.cx(), xr.cy(), 14.0, theme::FILL_1);
        canvas.draw_icon(IconId::X, IconWeight::Bold, xr.cx(), xr.cy(), 12.0, theme::LABEL_3);
        ui.click_tip("lp:clr-ic", xr, Action::LpFormClearIcon, "Clear");
    }
    widgets::draw_button(canvas, ui, "lp:br-ic", Rect::new(rect.right() - bi_w, y, bi_w, 28.0), "Browse Icon", Some(IconId::ImageSquare), false, app.launchpad.f_picking, design, Action::LpFormBrowseIcon);
    y += 38.0;

    // Group
    canvas.draw_text("Group", Rect::new(rect.x, y, lbl_w, 28.0), theme::footnote(design), theme::LABEL_2, Align::Left, VAlign::Middle);
    widgets::draw_text_field(canvas, ui, "lp:group", Rect::new(rect.x + lbl_w, y, fw, 28.0), &mut app.launchpad.f_group, "optional", false, true, design, 1);
    y += 38.0;

    // Validation error
    let target_err = match app.launchpad.f_target_status.as_str() {
        "unsupported" => Some("Only .exe, .lnk or http(s):// URLs are supported"),
        "missing" => Some("File no longer exists"),
        _ => None,
    };
    if let Some(err) = app.launchpad.f_error.as_deref().or(target_err) {
        let er = Rect::new(rect.x, y, rect.w, 22.0);
        canvas.fill_rrect(er, theme::RADIUS_SM, theme::FILL_1);
        canvas.draw_text(err, er.inset(10.0, 0.0), theme::caption(design), theme::RED, Align::Left, VAlign::Middle);
    }

    // Footer buttons
    let fy = rect.bottom() - 32.0;
    let can_submit = !app.launchpad.f_submitting
        && !app.launchpad.f_picking
        && !app.launchpad.f_title.text.trim().is_empty()
        && app.launchpad.f_target_status == "valid";
    let save_lbl = if is_edit { "Save" } else { "Add" };
    let sw = widgets::measure_button(canvas, save_lbl, false, design);
    let cw = widgets::measure_button(canvas, "Cancel", false, design);
    widgets::draw_button(canvas, ui, "lp:cancel", Rect::new(rect.right() - sw - 6.0 - cw, fy, cw, 28.0), "Cancel", None, false, false, design, Action::LpFormCancel);
    widgets::draw_button(canvas, ui, "lp:submit", Rect::new(rect.right() - sw, fy, sw, 28.0), save_lbl, None, true, !can_submit, design, Action::LpFormSubmit);
}

pub fn draw_suggestions_portal(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, body: Rect) {
    let q = app.launchpad.f_title.text.trim().to_string();
    if q.is_empty() { return; }
    let scored = rank_app_suggestions(app.merged_apps(), &q);
    if scored.is_empty() { return; }

    let design = app.persisted.settings.design;
    let row_h = 30.0;
    let h = scored.len() as f32 * row_h + 8.0;
    let notice_off = if app.launchpad.notice.as_ref().is_some_and(|(_, u)| *u > Instant::now()) { 28.0 } else { 0.0 };
    let x = body.x + 16.0 + 72.0;
    let w = (body.w - 32.0 - 72.0).max(120.0);
    let y = body.y + 36.0 + 4.0 + notice_off + 28.0 + 28.0 + 4.0;
    let r = Rect::new(x, y, w, h);

    canvas.draw_rrect_shadow(r, 10.0, 10.0, 14.0, Color::rgba(0, 0, 0, 0.6));
    canvas.fill_rrect(r, 10.0, theme::ELEVATED);
    canvas.stroke_rrect(r, 10.0, 1.0, theme::SEPARATOR);

    let ids: Vec<String> = scored.iter().map(|a| a.id.clone()).collect();
    for (i, item) in scored.iter().enumerate() {
        let rr = Rect::new(r.x + 4.0, r.y + 4.0 + i as f32 * row_h, r.w - 8.0, row_h);
        let id = format!("lp:sug:{i}");
        let hovered = ui.is_hovered(&id);
        if hovered { canvas.fill_rrect(rr, 6.0, theme::FILL_2); }
        let ic_r = Rect::new(rr.x + 8.0, rr.cy() - 8.0, 16.0, 16.0);
        if let Some(Some(url)) = app.apps.icons.get(&item.id) {
            canvas.draw_data_url_contain(url, ic_r, 4.0, 1.0);
        } else {
            canvas.fill_rrect(ic_r, 4.0, theme::FILL_2);
            let ch = item.name.chars().next().unwrap_or('?').to_uppercase().to_string();
            canvas.draw_text(&ch, ic_r, theme::caption(design).size(10.0).weight(600), theme::LABEL_3, Align::Center, VAlign::Middle);
        }
        canvas.draw_text(&item.name, Rect::new(ic_r.right() + 8.0, rr.y, rr.w - 36.0, rr.h), theme::footnote(design), if hovered { theme::LABEL } else { theme::LABEL_2 }, Align::Left, VAlign::Middle);
        ui.click_layer(id, rr, Action::LpFormPickSuggestion(i), 3);
    }
    app.ensure_app_icons(&ids);
}

pub fn rank_app_suggestions(apps: Vec<crate::app_types::MergedApp>, query: &str) -> Vec<crate::app_types::MergedApp> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<_> = apps
        .into_iter()
        .filter_map(|a| {
            let s = score_app(&a.name, q);
            (s > 0).then_some((a, s))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase())));
    scored.truncate(5);
    scored.into_iter().map(|(a, _)| a).collect()
}

pub fn move_id_to_index(ids: &mut Vec<String>, drag_id: &str, target_idx: usize) -> bool {
    let Some(from) = ids.iter().position(|id| id == drag_id) else {
        return false;
    };
    let to = target_idx.min(ids.len().saturating_sub(1));
    if from == to {
        return false;
    }
    let item = ids.remove(from);
    ids.insert(to, item);
    true
}

pub fn grid_slot_at(content_r: Rect, scroll_y: f32, count: usize, x: f32, y: f32) -> Option<usize> {
    if count == 0 || !content_r.contains(x, y) {
        return None;
    }
    let gap_x = 10.0;
    let gap_y = 12.0;
    let tile_w = (content_r.w - gap_x * (GRID_COLS - 1) as f32) / GRID_COLS as f32;
    let tile_h = 104.0;
    let col = (((x - content_r.x) / (tile_w + gap_x)).floor() as isize).clamp(0, (GRID_COLS - 1) as isize) as usize;
    let row = (((y - (content_r.y + 4.0) + scroll_y) / (tile_h + gap_y)).floor() as isize).max(0) as usize;
    Some((row * GRID_COLS + col).min(count - 1))
}

#[cfg(test)]
mod batch2_lp_tests {
    use super::{move_id_to_index, rank_app_suggestions};
    use crate::app_types::MergedApp;

    fn mk(id: &str, name: &str) -> MergedApp {
        MergedApp {
            id: id.into(),
            name: name.into(),
            target_path: String::new(),
            lnk_path: String::new(),
            kind: "exe".into(),
            is_added: false,
            available: true,
        }
    }

    #[test]
    fn suggestions_trim_and_tiebreak_alphabetically() {
        let apps = vec![mk("2", "Code Beta"), mk("1", "Code Alpha")];
        let ranked = rank_app_suggestions(apps, "  code  ");
        assert_eq!(ranked.first().map(|a| a.id.as_str()), Some("1"));
    }

    #[test]
    fn launchpad_reorder_moves_draft_ids_deterministically() {
        let mut ids = vec!["a".into(), "b".into(), "c".into()];
        assert!(move_id_to_index(&mut ids, "a", 1));
        assert_eq!(ids, vec!["b", "a", "c"]);
        // Re-evaluating at same slot 1 must be a no-op (no ping-pong!).
        assert!(!move_id_to_index(&mut ids, "a", 1));
        assert_eq!(ids, vec!["b", "a", "c"]);
    }
}
