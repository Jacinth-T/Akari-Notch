pub mod apps;
pub mod ask;
pub mod clipboard;
pub mod convert;
pub mod discord;
pub mod launchpad;
pub mod notes;
pub mod now_playing;
pub mod overview;
pub mod settings;
pub mod shelf;
pub mod system;
pub mod timer;
pub mod todos;
pub mod trading;
pub mod usage;
pub mod vault;
pub mod weather;

use std::time::Instant;

use crate::app::App;
use crate::app_types::{
    find_tab, DOCK_HEIGHT, HEADER_HEIGHT, NotchStatus, SETTINGS_TAB,
};
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::{format, ClockFormat, DesignMode};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, CursorKind, HitKind, HitZone, UiFrame};

/// Renders the entire notch window (transparent canvas 760×560 DIPs).
pub fn draw_notch(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App) {
    ui.begin_frame();
    let design = app.persisted.settings.design;

    let focus = app.persisted.focus_mode;
    let line = focus && app.persisted.settings.display.focus_style == crate::state::FocusStyle::Line;
    let live_id = app.live_activity_id();
    let slim_fs = app.persisted.settings.display.visibility == crate::state::VisibilityMode::SlimFullscreen
        && app.system.fullscreen
        && live_id != Some("system");
    let idle_line = !focus
        && (if slim_fs { crate::state::IdleStyle::Line } else { app.persisted.settings.display.idle_style })
            == crate::state::IdleStyle::Line;
    let alert = idle_line && app.persisted.timer.finished;
    let line_idle = idle_line && !alert;
    let shown_live = if line { None } else if idle_line { if alert { Some("timer") } else { None } } else { live_id };
    let show_clock = app.status != NotchStatus::Open && !line && !line_idle && shown_live.is_none();

    let w = snap_even(app.shape_w.value, canvas.scale);
    let h = snap_even(app.shape_h.value, canvas.scale);
    let r = app.shape_r.value.max(0.0);
    let ear = app.shape_ear.value.max(0.0);
    let shadow_op = app.shadow_op.value.clamp(0.0, 1.0);

    let body = Rect::new((canvas.w - w) * 0.5, 0.0, w, h);

    // Hit zone reported to hit_test.rs (Fitts margin, shared pure helper)
    let tight_hit = line || (line_idle && app.status != NotchStatus::Open);
    let hr = crate::backend::hit_test::compute_hit_rect(canvas.w, w, h, tight_hit, app.sticky_min_h);
    app.current_hit_rect = Rect::new(hr.x as f32, hr.y as f32, hr.w as f32, hr.h as f32);

    let root_op = if focus && !line { 0.5 } else { 1.0 };
    canvas.push_opacity(root_op);

    // 1. Black notch silhouette + concave top ears + floating shadow
    canvas.draw_notch_shape(body, r, ear, shadow_op);

    // Register base notch hit zone (non-interactive so triple-click exits focus mode)
    ui.push_hit(HitZone {
        id: "notch-bg".into(),
        rect: body,
        kind: HitKind::Click(Action::NotchClick),
        cursor: if app.dragging_window { CursorKind::Grabbing } else { CursorKind::Default },
        tooltip: None,
        interactive: false,
        layer: 0,
    });

    // 2. Clipped notch interior
    canvas.with_clip_rounded(body, 0.0, 0.0, r, r, |c| {
        // Closed Live Activity
        if app.status != NotchStatus::Open {
            if let Some(lid) = shown_live {
                let box_w = if lid == "system" { 436.0 } else { 284.0 };
                let box_h = 30.0;
                let box_r = Rect::new((c.w - box_w) * 0.5, 0.0, box_w, box_h);
                match lid {
                    "system" => system::draw_live(c, app, box_r),
                    "timer" => timer::draw_live(c, app, box_r),
                    "discord" => discord::draw_live(c, app, box_r),
                    "media" => now_playing::draw_live(c, app, box_r),
                    _ => {}
                }
            }
        }

        // Closed Clock
        if show_clock {
            let p = &app.system.privacy;
            let call_unmuted = app.snapshots.discord.call.as_ref().is_some_and(|c| !c.mute);
            let has_dots = app.persisted.settings.privacy_dots && (p.screen || p.mic || p.camera || call_unmuted);
            let shift_x = if has_dots { -6.0 } else { 0.0 };
            draw_clock_readout(
                c,
                Rect::new(body.x + shift_x, body.y, body.w, body.h),
                app.persisted.settings.units.clock,
                design,
                Align::Center,
            );
        }

        // Privacy Dots
        if !line && !idle_line && app.persisted.settings.privacy_dots {
            draw_privacy_dots(c, app);
        }

        // Open content (animated opacity + slight translateY + subtle blur)
        let open_op = app.open_op.value;
        if open_op > 0.01 {
            let (tw, th) = app.active_tab_size();
            let open_r = Rect::new((c.w - tw) * 0.5, 0.0, tw, th);
            let y_off = -6.0 * (1.0 - open_op);
            let blur = (1.0 - open_op) * 5.0;

            c.with_opacity_blur(body, open_op, blur, |c2| {
                c2.push_translate(0.0, y_off);
                let tab = find_tab(&app.active_tab);

                // Header (h = HEADER_HEIGHT + 4 = 36)
                let hdr_r = Rect::new(open_r.x, open_r.y, open_r.w, HEADER_HEIGHT + 4.0);
                draw_header(c2, ui, app, tab.id, tab.label, hdr_r, design);

                // View body
                let view_r = Rect::new(open_r.x, hdr_r.bottom(), open_r.w, (open_r.h - hdr_r.h - DOCK_HEIGHT).max(0.0));
                ui.push_clip(view_r);
                c2.with_clip(view_r, |c3| {
                    match tab.id {
                        "overview" => overview::draw(c3, ui, app, view_r),
                        "media" => now_playing::draw(c3, ui, app, view_r),
                        "timer" => timer::draw(c3, ui, app, view_r),
                        "todos" => todos::draw(c3, ui, app, view_r),
                        "notes" => notes::draw(c3, ui, app, view_r),
                        "clipboard" => clipboard::draw(c3, ui, app, view_r),
                        "shelf" => shelf::draw(c3, ui, app, view_r),
                        "ask" => ask::draw(c3, ui, app, view_r),
                        "convert" => convert::draw(c3, ui, app, view_r),
                        "trading" => trading::draw(c3, ui, app, view_r),
                        "usage" => usage::draw(c3, ui, app, view_r),
                        "weather" => weather::draw(c3, ui, app, view_r),
                        "system" => system::draw(c3, ui, app, view_r),
                        "discord" => discord::draw(c3, ui, app, view_r),
                        "vault" => vault::draw(c3, ui, app, view_r),
                        "apps" => apps::draw(c3, ui, app, view_r),
                        "launchpad" => launchpad::draw(c3, ui, app, view_r),
                        "settings" => settings::draw(c3, ui, app, view_r),
                        _ => {}
                    }
                });
                ui.pop_clip();

                // Dock (h = 48)
                let dock_r = Rect::new(open_r.x, open_r.bottom() - DOCK_HEIGHT, open_r.w, DOCK_HEIGHT);
                draw_dock(c2, ui, app, dock_r);

                c2.pop_transform();
            });
        }
    });

    // 3. Portaled floating overlays (drawn outside notch clip so shadows/menus look razor-sharp)
    if let Some(lp_drag) = app.launchpad.drag.clone() {
        if lp_drag.active {
            if let Some(entry) = app.persisted.launchpad.iter().find(|e| e.id == lp_drag.id) {
                launchpad::draw_drag_ghost(canvas, app, entry, &lp_drag);
            }
        }
    }

    if let Some(popup) = app.select_popup.clone() {
        widgets::draw_select_popup(canvas, ui, &popup, design, body);
    }

    if let Some(menu) = app.context_menu.clone() {
        widgets::draw_context_menu(canvas, ui, &menu, design, body);
    }

    // Launchpad suggestion dropdown portal
    if app.status == NotchStatus::Open && app.active_tab == "launchpad" && app.launchpad.form_open && app.launchpad.f_suggestions_open {
        launchpad::draw_suggestions_portal(canvas, ui, app, body);
    }

    // Subtle hover tooltip after delay, anchored to its hit zone and cleared if state/anchor changed
    if let Some(tip) = app.tooltip_state.clone() {
        let live_anchor = ui
            .hits
            .iter()
            .find(|z| z.id == tip.id && z.tooltip.as_deref() == Some(tip.text.as_str()))
            .map(|z| z.rect);
        match crate::app::tooltip_decision(
            app.status == NotchStatus::Open,
            app.persisted.focus_mode,
            live_anchor.is_some(),
            tip.since.elapsed().as_millis(),
        ) {
            crate::app::TooltipDecision::HideAndClear => {
                app.tooltip_state = None;
                app.last_hovered_id = None;
                ui.hovered_id = None;
            }
            crate::app::TooltipDecision::Wait => {}
            crate::app::TooltipDecision::Show => {
                let anchor = live_anchor.unwrap_or(tip.rect);
                crate::ui::draw_tooltip(canvas, &tip.text, anchor, design);
            }
        }
    }

    canvas.pop_opacity();
}

pub fn draw_clock_readout(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    fmt: ClockFormat,
    design: DesignMode,
    align: Align,
) {
    let (time_s, period) = format::format_time_parts_local(fmt);
    let techno = design == DesignMode::Techno;
    let time_st = crate::gfx::TextStyle {
        family: theme::clock_font(design),
        size: if techno { 13.0 } else { 12.0 },
        line_height: if techno { 16.0 } else { 16.0 },
        weight: if techno { 400 } else { 500 },
        tracking_em: 0.0,
        tabular: !techno,
        italic: false,
        ellipsis: false,
        wrap: false,
    };
    let period_st = crate::gfx::TextStyle {
        family: theme::clock_font(design),
        size: 10.0,
        line_height: 14.0,
        weight: if techno { 400 } else { 500 },
        tracking_em: 0.0,
        tabular: false,
        italic: false,
        ellipsis: false,
        wrap: false,
    };

    let cell_w = if techno { 13.0 * 0.78 } else { 0.0 };
    let mut time_w = 0.0;
    if techno {
        for ch in time_s.chars() {
            if ch.is_ascii_digit() {
                time_w += cell_w;
            } else {
                let (cw, _) = canvas.measure_text(&ch.to_string(), time_st, 40.0);
                time_w += cw;
            }
        }
    } else {
        time_w = canvas.measure_text(&time_s, time_st, 120.0).0;
    }

    let p_w = if period.is_empty() { 0.0 } else { 4.0 + canvas.measure_text(period, period_st, 40.0).0 };
    let total_w = time_w + p_w;
    let mut x = match align {
        Align::Left => rect.x,
        Align::Center => rect.cx() - total_w * 0.5,
        Align::Right => rect.right() - total_w,
    };

    if techno {
        for ch in time_s.chars() {
            let s = ch.to_string();
            if ch.is_ascii_digit() {
                canvas.draw_text(&s, Rect::new(x, rect.y, cell_w, rect.h), time_st, theme::LABEL, Align::Center, VAlign::Middle);
                x += cell_w;
            } else {
                let (cw, _) = canvas.measure_text(&s, time_st, 40.0);
                canvas.draw_text(&s, Rect::new(x, rect.y, cw + 1.0, rect.h), time_st, theme::LABEL, Align::Left, VAlign::Middle);
                x += cw;
            }
        }
    } else {
        canvas.draw_text(&time_s, Rect::new(x, rect.y, time_w + 2.0, rect.h), time_st, theme::LABEL, Align::Left, VAlign::Middle);
        x += time_w;
    }

    if !period.is_empty() {
        canvas.draw_text(period, Rect::new(x + 4.0, rect.y + 0.5, p_w, rect.h), period_st, Color::rgba(255, 255, 255, 0.70), Align::Left, VAlign::Middle);
    }
}

fn draw_privacy_dots(canvas: &mut Canvas<'_>, app: &App) {
    let p = &app.system.privacy;
    let call = app.snapshots.discord.call.as_ref();
    let talk = p.mic || p.camera || call.is_some_and(|c| !c.mute);
    let mut dots: Vec<(Color, bool)> = Vec::new();
    if p.screen {
        dots.push((theme::RED, false));
    }
    if talk {
        dots.push((theme::GREEN, call.is_some_and(|c| c.speaking)));
    }
    if dots.is_empty() {
        return;
    }
    let mut x = canvas.w * 0.5 + 24.0;
    for (col, pulse) in dots {
        let glow = if pulse {
            6.0 * (0.5 + 0.5 * (app.ui.anim_time * 2.8).sin())
        } else {
            0.0
        };
        canvas.draw_glow_circle(x + 3.0, 15.0, 3.0, glow, col);
        x += 11.0; // 6px dot + 5px gap
    }
}

fn draw_header(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    app: &mut App,
    tab_id: &str,
    title: &str,
    rect: Rect,
    design: DesignMode,
) {
    // Empty header space = window drag handle
    ui.push_hit(HitZone {
        id: "hdr-drag".into(),
        rect,
        kind: HitKind::DragHandle,
        cursor: if app.dragging_window { CursorKind::Grabbing } else { CursorKind::Default },
        tooltip: None,
        interactive: false,
        layer: 0,
    });

    // Title (left)
    canvas.draw_text(
        title,
        Rect::new(rect.x + 16.0, rect.y, 180.0, rect.h),
        theme::heading_title(design),
        theme::LABEL,
        Align::Left,
        VAlign::Middle,
    );

    // Centered header clock (hidden on overview, clipboard, trading, ask)
    if !matches!(tab_id, "overview" | "clipboard" | "trading" | "ask") {
        draw_clock_readout(canvas, rect, app.persisted.settings.units.clock, design, Align::Center);
    }

    // Right fixed buttons: Focus mode + Pin
    let mut rx = rect.right() - 16.0 - 28.0;
    let is_pinned = app.pinned;
    widgets::draw_header_button(
        canvas,
        ui,
        "hdr:pin",
        Rect::new(rx, rect.cy() - 14.0, 28.0, 28.0),
        IconId::PushPin,
        if is_pinned { IconWeight::Fill } else { IconWeight::Bold },
        is_pinned,
        false,
        None,
        if is_pinned { "Unpin" } else { "Keep open" },
        Action::TogglePin,
    );
    rx -= 32.0;
    widgets::draw_header_button(
        canvas,
        ui,
        "hdr:focus",
        Rect::new(rx, rect.cy() - 14.0, 28.0, 28.0),
        IconId::Selection,
        IconWeight::Bold,
        false,
        false,
        None,
        "Focus mode (click 3× to exit)",
        Action::EnterFocusMode,
    );
    rx -= 4.0;

    // Tab-specific HeaderActions rendered right-to-left starting at rx
    match tab_id {
        "overview" => {
            let p = app.is_presenting();
            widgets::draw_header_button(
                canvas,
                ui,
                "ov:pres",
                Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0),
                if p { IconId::EyeSlash } else { IconId::Eye },
                if p { IconWeight::Fill } else { IconWeight::Bold },
                p,
                false,
                None,
                if p { "End presentation mode" } else { "Presentation mode" },
                Action::TogglePresentation,
            );
        }
        "clipboard" if !app.clipboard.items.is_empty() => {
            widgets::draw_header_button(
                canvas,
                ui,
                "cl:clear",
                Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0),
                IconId::Trash,
                IconWeight::Bold,
                false,
                false,
                None,
                "Clear all",
                Action::ClipClear,
            );
            let seg_w = widgets::measure_segmented(canvas, &["All", "Text", "Links", "Images", "Files"], true, design);
            let opts = [
                ("All", Action::ClipFilter("all".into())),
                ("Text", Action::ClipFilter("text".into())),
                ("Links", Action::ClipFilter("link".into())),
                ("Images", Action::ClipFilter("image".into())),
                ("Files", Action::ClipFilter("files".into())),
            ];
            let idx = match app.clipboard.filter.as_str() {
                "text" => 1, "link" => 2, "image" => 3, "files" => 4, _ => 0,
            };
            widgets::draw_segmented(canvas, ui, "clip-filter", rx - 32.0 - seg_w, rect.cy() - 12.0, &opts, idx, true, design);
        }
        "shelf" if !app.persisted.shelf.is_empty() => {
            widgets::draw_header_button(canvas, ui, "sh:clr", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::Trash, IconWeight::Bold, false, false, None, "Clear shelf", Action::ShelfClear);
            let all_cp = app.shelf.copied_key.as_ref().is_some_and(|(k, u)| k == "all" && *u > Instant::now());
            widgets::draw_header_button(canvas, ui, "sh:cpall", Rect::new(rx - 60.0, rect.cy() - 14.0, 28.0, 28.0), if all_cp { IconId::Check } else { IconId::Copy }, IconWeight::Bold, false, false, None, if all_cp { "Copied" } else { "Copy all" }, Action::ShelfCopyAll);
            let cnt = app.persisted.shelf.len();
            let s = format!("{cnt} {}", if cnt == 1 { "file" } else { "files" });
            canvas.draw_text(&s, Rect::new(rx - 128.0, rect.y, 60.0, rect.h), theme::caption(design).tabular(), theme::LABEL_3, Align::Right, VAlign::Middle);
        }
        "ask" => {
            widgets::draw_header_button(canvas, ui, "ask:clr", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::X, IconWeight::Bold, false, app.ask.messages.is_empty(), None, "Clear chat", Action::AskClear);
            let prov = app.persisted.settings.ask.provider;
            let cfg = app.persisted.settings.ask.config(prov);
            let lbl = if cfg.model.is_empty() { prov.label().to_string() } else { cfg.model };
            let (tw, _) = canvas.measure_text(&lbl, theme::caption(design), 160.0);
            let mw = tw.min(160.0) + 6.0;
            let mr = Rect::new(rx - 32.0 - mw, rect.cy() - 10.0, mw, 20.0);
            canvas.draw_text(&lbl, mr, theme::caption(design), if ui.is_hovered("ask:model") { theme::LABEL_2 } else { theme::LABEL_3 }, Align::Right, VAlign::Middle);
            ui.click_tip("ask:model", mr, Action::OpenSettingsSection("ask".into()), "Change model in Settings");
        }
        "convert" => {
            let opts = [("Files", Action::ConvertMode(false)), ("Units", Action::ConvertMode(true))];
            let sw = widgets::measure_segmented(canvas, &["Files", "Units"], true, design);
            widgets::draw_segmented(canvas, ui, "convert-mode", rx - sw, rect.cy() - 12.0, &opts, if app.convert.units_mode { 1 } else { 0 }, true, design);
        }
        "trading" if app.trading.data.is_some() => {
            widgets::draw_header_button(canvas, ui, "tr:ref", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::ArrowClockwise, IconWeight::Bold, false, false, None, "Refresh", Action::TradingRefresh);
            let opts = [
                ("1D", Action::TradingRange("1d".into())),
                ("7D", Action::TradingRange("7d".into())),
                ("30D", Action::TradingRange("30d".into())),
                ("All", Action::TradingRange("all".into())),
            ];
            let sw = widgets::measure_segmented(canvas, &["1D", "7D", "30D", "All"], true, design);
            let idx = match app.persisted.trading_range.as_str() { "7d" => 1, "30d" => 2, "all" => 3, _ => 0 };
            let sx = rx - 32.0 - sw;
            widgets::draw_segmented(canvas, ui, "trading-range", sx, rect.cy() - 12.0, &opts, idx, true, design);
            if app.persisted.settings.trading.env == crate::state::TradingEnv::Demo {
                let badge = Rect::new(sx - 46.0, rect.cy() - 9.0, 40.0, 18.0);
                canvas.fill_rrect(badge, 9.0, theme::FILL_2);
                canvas.draw_text("Demo", badge, theme::caption(design), theme::LABEL_2, Align::Center, VAlign::Middle);
            }
        }
        "usage" => {
            let u = &app.persisted.settings.usage;
            if u.claude || u.codex || u.gemini || u.cursor {
                widgets::draw_header_button(canvas, ui, "us:cfg", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::SlidersHorizontal, IconWeight::Bold, false, false, None, "Manage providers", Action::OpenSettingsSection("usage".into()));
                widgets::draw_header_button(canvas, ui, "us:ref", Rect::new(rx - 60.0, rect.cy() - 14.0, 28.0, 28.0), IconId::ArrowClockwise, IconWeight::Bold, false, false, None, "Refresh", Action::UsageRefresh);
            }
        }
        "discord" => {
            widgets::draw_header_button(canvas, ui, "dc:cfg", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::SlidersHorizontal, IconWeight::Bold, false, false, None, "Set up Discord", Action::OpenSettingsSection("discord".into()));
        }
        "vault" => {
            if let Some(st) = &app.vault.status {
                if st.has_pin && !st.unreadable && app.vault.screen == crate::app_types::VaultScreen::List && !app.is_presenting() {
                    widgets::draw_header_button(canvas, ui, "va:add", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::Plus, IconWeight::Bold, false, false, None, "Add", Action::VaultOpenAdd);
                    widgets::draw_header_button(canvas, ui, "va:lock", Rect::new(rx - 60.0, rect.cy() - 14.0, 28.0, 28.0), if st.unlocked { IconId::LockSimpleOpen } else { IconId::LockSimple }, IconWeight::Bold, st.unlocked, false, None, if st.unlocked { "Lock" } else { "Unlock" }, Action::VaultToggleLock);
                }
            }
        }
        "launchpad" if !app.launchpad.form_open => {
            widgets::draw_header_button(canvas, ui, "lp:add", Rect::new(rx - 28.0, rect.cy() - 14.0, 28.0, 28.0), IconId::Plus, IconWeight::Bold, false, false, None, "Add app", Action::LpOpenAdd);
        }
        _ => {}
    }
}

fn draw_dock(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let visible = app.visible_tabs();
    let count = visible.len();
    let mut btn_sz = 32.0;
    let mut gap = 2.0;
    let mut sep_w = 13.0; // mx-1.5 (6*2) + 1px line
    let max_w = (rect.w - 28.0).max(160.0);
    let total_for = |b: f32, g: f32, s: f32| count as f32 * b + count.saturating_sub(1) as f32 * g + s + b;
    let mut total_w = total_for(btn_sz, gap, sep_w);
    if total_w > max_w {
        let scale = max_w / total_w;
        btn_sz = (btn_sz * scale).floor().max(22.0);
        gap = (gap * scale).max(1.0);
        sep_w = (sep_w * scale).max(7.0);
        total_w = total_for(btn_sz, gap, sep_w);
    }
    let ic_sz = (btn_sz * 0.5).clamp(13.0, 16.0);
    let mut x = rect.cx() - total_w * 0.5;
    let by = rect.cy() - btn_sz * 0.5;

    let active_id = app.active_tab.clone();
    let mut target_pill_x = x;
    let mut bx = x;
    for tab in &visible {
        if tab.id == active_id {
            target_pill_x = bx;
        }
        bx += btn_sz + gap;
    }
    if active_id == SETTINGS_TAB.id {
        target_pill_x = bx - gap + sep_w;
    }

    let pill_x = ui.pill_pos("dock-pill", target_pill_x);
    canvas.fill_rrect(Rect::new(pill_x, by, btn_sz, btn_sz), (btn_sz * 0.31).clamp(7.0, 10.0), theme::FILL_2);

    for tab in &visible {
        let br = Rect::new(x, by, btn_sz, btn_sz);
        let id = format!("dk:{}", tab.id);
        let active = tab.id == active_id;
        let sc = ui.press_scale(&id, false);
        if (sc - 1.0).abs() > 0.001 {
            canvas.push_scale_around(br.cx(), br.cy(), sc, sc);
        }
        let col = if active {
            theme::LABEL
        } else if ui.is_hovered(&id) {
            theme::LABEL_2
        } else {
            theme::LABEL_3
        };
        canvas.draw_icon(
            tab.icon,
            if active { IconWeight::Fill } else { IconWeight::Bold },
            br.cx(),
            br.cy(),
            ic_sz,
            col,
        );
        if (sc - 1.0).abs() > 0.001 {
            canvas.pop_transform();
        }
        ui.click_tip(id, br, Action::NavigateTab(tab.id.to_string()), tab.label);
        x += btn_sz + gap;
    }

    // Vertical divider
    let sep_pad = ((sep_w - 1.0) * 0.5).max(3.0);
    let sep_x = x - gap + sep_pad;
    canvas.fill_rect(Rect::new(sep_x, rect.cy() - 8.0, 1.0, 16.0), theme::SEPARATOR);

    // Settings gear button
    let gr = Rect::new(sep_x + 1.0 + sep_pad, by, btn_sz, btn_sz);
    let active = active_id == SETTINGS_TAB.id;
    let sc = ui.press_scale("dk:settings", false);
    if (sc - 1.0).abs() > 0.001 {
        canvas.push_scale_around(gr.cx(), gr.cy(), sc, sc);
    }
    let col = if active {
        theme::LABEL
    } else if ui.is_hovered("dk:settings") {
        theme::LABEL_2
    } else {
        theme::LABEL_3
    };
    canvas.draw_icon(
        IconId::GearSix,
        if active { IconWeight::Fill } else { IconWeight::Bold },
        gr.cx(),
        gr.cy(),
        ic_sz,
        col,
    );
    if (sc - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    ui.click_tip("dk:settings", gr, Action::ToggleSettings, "Settings");
}

fn snap_even(v: f32, dpr: f32) -> f32 {
    (((v * dpr) / 2.0).round() * 2.0) / dpr.max(0.5)
}
