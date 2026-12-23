use std::time::Instant;

use crate::app::App;
use crate::app_types::{find_tab, VaultSettingsPinStep};
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::state::{
    AskEffort, AskProvider, ClockFormat, DesignMode, FocusStyle, GamingMode, HoverDelay,
    IdleStyle, OpenMode, TempUnit, TradingEnv, VisibilityMode,
};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, CursorKind, HitKind, HitZone, SliderTarget, UiFrame};

const PAGES: &[(&str, &str, IconId)] = &[
    ("general", "General", IconId::SlidersHorizontal),
    ("display", "Display", IconId::Monitor),
    ("tools", "Tools", IconId::SquaresFour),
    ("options", "Tool options", IconId::Wrench),
    ("ai", "AI", IconId::Sparkle),
    ("accounts", "Connections", IconId::Plugs),
];

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 6.0);

    // Left sidebar nav (w = 136)
    let nav_w = 136.0;
    let active_page = app.settings_ui.page.clone();
    let mut ny = body.y;
    let mut active_ny = ny;
    for &(id, _, _) in PAGES {
        if id == active_page { active_ny = ny; }
        ny += 34.0;
    }
    let pill_y = ui.pill_pos("settings-page", active_ny);
    canvas.fill_rrect(Rect::new(body.x, pill_y, nav_w, 32.0), theme::RADIUS_SM, theme::FILL_2);

    ny = body.y;
    for &(id, lbl, ic) in PAGES {
        let rr = Rect::new(body.x, ny, nav_w, 32.0);
        let active = id == active_page;
        let bid = format!("sp:{id}");
        let fg = if active { theme::LABEL } else if ui.is_hovered(&bid) { theme::LABEL_2 } else { theme::LABEL_3 };
        canvas.draw_icon(ic, if active { IconWeight::Fill } else { IconWeight::Bold }, rr.x + 17.5, rr.cy(), 15.0, fg);
        canvas.draw_text(lbl, Rect::new(rr.x + 33.0, rr.y, rr.w - 40.0, rr.h), theme::body(design), fg, Align::Left, VAlign::Middle);
        ui.click(bid, rr, Action::SettingsPage(id.into()));
        ny += 34.0;
    }

    // Right scrollable content
    let pane = Rect::new(body.x + nav_w + 12.0, body.y, (body.w - nav_w - 12.0).max(100.0), body.h);
    let total_h = measure_page_height(app, &active_page);
    let max_scroll = (total_h - pane.h).max(0.0);
    app.settings_ui.scroll_y = app.settings_ui.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("settings-pane", pane, max_scroll, false);

    ui.push_clip(pane);
    canvas.with_clip(pane, |c| {
        let mut y = pane.y - app.settings_ui.scroll_y;
        match active_page.as_str() {
            "general" => draw_general(c, ui, app, pane.x, &mut y, pane.w, design),
            "display" => draw_display(c, ui, app, pane.x, &mut y, pane.w, design),
            "tools" => draw_tools(c, ui, app, pane.x, &mut y, pane.w, design),
            "options" => draw_options(c, ui, app, pane.x, &mut y, pane.w, design),
            "ai" => draw_ai(c, ui, app, pane.x, &mut y, pane.w, design),
            "accounts" => draw_accounts(c, ui, app, pane.x, &mut y, pane.w, design),
            _ => {}
        }
    });
    ui.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn measure_page_height_for(
    page: &str,
    is_hover: bool,
    has_multi: bool,
    has_off: bool,
    extra_fps: bool,
    show_off_note: bool,
    tool_count: usize,
    weather_searching: bool,
    has_pin: bool,
    show_hello: bool,
    show_pin_opts: bool,
    pin_step: bool,
    is_custom_ai: bool,
) -> f32 {
    match page {
        "general" => 16.0 + ((if is_hover { 4 } else { 3 }) as f32 * 40.0 + 8.0) + 12.0 + 16.0 + 134.0 + 24.0,
        "display" => {
            let win_h = 48.0 + if has_multi { 40.0 } else { 0.0 } + if has_off { 48.0 } else { 0.0 } + 48.0;
            let game_h = if extra_fps { 96.0 } else { 48.0 };
            let pres_h = if show_off_note { 144.0 } else { 96.0 };
            18.0 + win_h + 16.0 + 18.0 + 96.0 + 16.0 + 18.0 + game_h + 16.0 + 18.0 + 48.0 + 16.0 + 18.0 + pres_h + 24.0
        }
        "tools" => 18.0 + tool_count as f32 * 36.0 + 24.0,
        "options" => {
            let wx_h = 128.0 + if weather_searching { 148.0 } else { 0.0 };
            let vault_h = if !has_pin {
                48.0
            } else {
                (if show_hello { 48.0 } else { 0.0 })
                    + (if show_pin_opts { 136.0 } else { 0.0 })
                    + 48.0
                    + (if pin_step { 104.0 } else { 0.0 })
            };
            18.0 + 40.0 + 16.0 + 18.0 + wx_h + 16.0 + 18.0 + 128.0 + 16.0 + 18.0 + vault_h + 24.0
        }
        "ai" => 18.0 + (176.0 + if is_custom_ai { 48.0 } else { 0.0 }) + 16.0 + 18.0 + 240.0 + 12.0 + 28.0,
        "accounts" => 18.0 + 168.0 + 16.0 + 18.0 + 176.0 + 12.0 + 28.0,
        _ => 400.0,
    }
}

fn measure_page_height(app: &App, page: &str) -> f32 {
    let s = &app.persisted.settings;
    let d = &s.display;
    let fps_err = app.system.fps_error.as_deref();
    let presenting = app.is_presenting();
    let st = app.vault.status.as_ref();
    measure_page_height_for(
        page,
        s.open_mode == OpenMode::Hover,
        app.settings_ui.monitors.len() > 1,
        d.offset.abs() > 0.5,
        matches!(fps_err, Some("no-admin" | "relogin")),
        s.presentation.auto && app.system.privacy.screen && !presenting,
        s.tools.len(),
        app.settings_ui.weather_searching,
        st.is_some_and(|v| v.has_pin),
        app.vault.hello_supported,
        st.is_some_and(|v| !v.hello),
        app.vault.settings_pin_step.is_some(),
        s.ask.provider == AskProvider::Custom,
    )
}

fn draw_general(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    let s = app.persisted.settings.clone();
    // Behavior
    widgets::draw_group_title(canvas, x, *y, w, "Behavior", design);
    *y += 16.0;
    let is_hover = s.open_mode == OpenMode::Hover;
    let rows = if is_hover { 4 } else { 3 };
    let card = Rect::new(x, *y, w, rows as f32 * 40.0 + 8.0);
    widgets::draw_group_card(canvas, card);

    let mut ry = card.y;
    let r = Rect::new(x, ry, w, 40.0);
    widgets::draw_row_labels(canvas, r, 120.0, "Open on", None, design);
    let sw = widgets::measure_segmented(canvas, &["Hover", "Click"], true, design);
    widgets::draw_segmented(canvas, ui, "open-mode", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Hover", Action::SettingsSetOpenMode(OpenMode::Hover)), ("Click", Action::SettingsSetOpenMode(OpenMode::Click))], if is_hover { 0 } else { 1 }, true, design);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);

    if is_hover {
        let r = Rect::new(x, ry, w, 40.0);
        widgets::draw_row_labels(canvas, r, 180.0, "Hover delay", None, design);
        let sw = widgets::measure_segmented(canvas, &["Fast", "Normal", "Patient"], true, design);
        let idx = match s.hover_delay { HoverDelay::Fast => 0, HoverDelay::Normal => 1, HoverDelay::Patient => 2 };
        widgets::draw_segmented(canvas, ui, "hover-delay", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Fast", Action::SettingsSetHoverDelay(HoverDelay::Fast)), ("Normal", Action::SettingsSetHoverDelay(HoverDelay::Normal)), ("Patient", Action::SettingsSetHoverDelay(HoverDelay::Patient))], idx, true, design);
        ry += 40.0;
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    }

    let r = Rect::new(x, ry, w, 40.0);
    widgets::draw_row_labels(canvas, r, 50.0, "Start with Windows", None, design);
    widgets::draw_switch(canvas, ui, "st:auto", r.right() - 42.0, r.cy() - 9.0, app.settings_ui.autostart, Action::SettingsToggleAutostart);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);

    let r = Rect::new(x, ry, w, 48.0);
    widgets::draw_row_labels(canvas, r, 140.0, "Shortcut", Some("Opens and closes the notch from anywhere"), design);
    let mut kx = r.right() - 12.0;
    for k in ["Space", "Alt", "Ctrl"] {
        let tw = canvas.measure_text(k, theme::caption(design), 60.0).0 + 12.0;
        kx -= tw;
        let kr = Rect::new(kx, r.cy() - 10.0, tw, 20.0);
        canvas.fill_rrect(kr, 5.0, theme::FILL_2);
        canvas.draw_text(k, kr, theme::caption(design), theme::LABEL_2, Align::Center, VAlign::Middle);
        kx -= 4.0;
    }
    canvas.draw_icon(IconId::Keyboard, IconWeight::Bold, kx - 8.0, r.cy(), 13.0, theme::LABEL_3);

    *y = card.bottom() + 12.0;

    // Appearance
    widgets::draw_group_title(canvas, x, *y, w, "Appearance", design);
    *y += 16.0;
    let card2 = Rect::new(x, *y, w, 134.0);
    widgets::draw_group_card(canvas, card2);
    let mut ry = card2.y;

    let r = Rect::new(x, ry, w, 54.0);
    widgets::draw_row_labels(canvas, r, 136.0, "Design", Some("Classic keeps the original look. Techno uses the new fonts."), design);
    let sw = widgets::measure_segmented(canvas, &["Classic", "Techno"], true, design);
    widgets::draw_segmented(canvas, ui, "clock-design", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Classic", Action::SettingsSetDesign(DesignMode::Classic)), ("Techno", Action::SettingsSetDesign(DesignMode::Techno))], if s.design == DesignMode::Classic { 0 } else { 1 }, true, design);
    ry += 54.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);

    let r = Rect::new(x, ry, w, 40.0);
    widgets::draw_row_labels(canvas, r, 100.0, "Clock", None, design);
    let sw = widgets::measure_segmented(canvas, &["24 h", "12 h"], true, design);
    widgets::draw_segmented(canvas, ui, "clock-format", r.right() - 12.0 - sw, r.cy() - 12.0, &[("24 h", Action::SettingsSetClockFormat(ClockFormat::H24)), ("12 h", Action::SettingsSetClockFormat(ClockFormat::H12))], if s.units.clock == ClockFormat::H24 { 0 } else { 1 }, true, design);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);

    let r = Rect::new(x, ry, w, 40.0);
    widgets::draw_row_labels(canvas, r, 50.0, "Show clock while music plays", None, design);
    widgets::draw_switch(canvas, ui, "st:cwm", r.right() - 42.0, r.cy() - 9.0, s.clock_while_music, Action::SettingsToggleClockWhileMusic);
    *y = card2.bottom() + 24.0;
}

fn draw_display(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    let s = app.persisted.settings.clone();
    let d = &s.display;
    // Window group
    widgets::draw_group_title(canvas, x, *y, w, "Window", design);
    *y += 18.0;
    let has_multi = app.settings_ui.monitors.len() > 1;
    let has_off = d.offset.abs() > 0.5;
    let card_h = 48.0 + if has_multi { 40.0 } else { 0.0 } + if has_off { 48.0 } else { 0.0 } + 48.0;
    let card = Rect::new(x, *y, w, card_h);
    widgets::draw_group_card(canvas, card);
    let mut ry = card.y;

    let vis_hint = match d.visibility {
        VisibilityMode::Always => "Stays above every window, even in full screen",
        VisibilityMode::HideFullscreen => "Hides during games, videos and presentations",
        VisibilityMode::SlimFullscreen => "Shrinks to a thin line during full-screen apps",
    };
    let r = Rect::new(x, ry, w, 48.0);
    let sw = widgets::measure_segmented(canvas, &["Always on top", "Full screen: hide", "Slim in full screen"], true, design);
    widgets::draw_row_labels(canvas, r, sw + 16.0, "Visibility", Some(vis_hint), design);
    let v_idx = match d.visibility { VisibilityMode::Always => 0, VisibilityMode::HideFullscreen => 1, VisibilityMode::SlimFullscreen => 2 };
    widgets::draw_segmented(canvas, ui, "display-visibility", r.right() - 12.0 - sw, r.cy() - 12.0, &[
        ("Always on top", Action::SettingsSetVisibility(VisibilityMode::Always)),
        ("Full screen: hide", Action::SettingsSetVisibility(VisibilityMode::HideFullscreen)),
        ("Slim in full screen", Action::SettingsSetVisibility(VisibilityMode::SlimFullscreen)),
    ], v_idx, true, design);
    ry += 48.0;

    if has_multi {
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
        let r = Rect::new(x, ry, w, 40.0);
        widgets::draw_row_labels(canvas, r, 210.0, "Monitor", None, design);
        let cur_mon = d.monitor.as_deref()
            .and_then(|n| app.settings_ui.monitors.iter().enumerate().find(|(_, m)| m.name == n))
            .or_else(|| app.settings_ui.monitors.iter().enumerate().find(|(_, m)| m.primary))
            .or_else(|| app.settings_ui.monitors.iter().enumerate().next());
        let lbl = cur_mon.map(|(i, m)| format!("{} · {}×{}", if m.primary { "Main display".to_string() } else { format!("Display {}", i + 1) }, m.width, m.height)).unwrap_or_default();
        widgets::draw_select_trigger(canvas, ui, "st:mon", Rect::new(r.right() - 210.0, r.cy() - 14.0, 198.0, 28.0), &lbl, design, Action::SettingsOpenMonitorSelect);
        ry += 40.0;
    }
    if has_off {
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
        let r = Rect::new(x, ry, w, 48.0);
        widgets::draw_row_labels(canvas, r, 150.0, "Position", Some("Drag the notch (closed, or by its header) to move it"), design);
        let bw = widgets::measure_button(canvas, "Reset to center", true, design);
        widgets::draw_button(canvas, ui, "st:ctr", Rect::new(r.right() - 12.0 - bw, r.cy() - 14.0, bw, 28.0), "Reset to center", Some(IconId::ArrowsInLineHorizontal), false, false, design, Action::SettingsResetOffset);
        ry += 48.0;
    }
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    let r = Rect::new(x, ry, w, 48.0);
    let idle_hint = if d.idle_style == IdleStyle::Line {
        "Just a thin line – music etc. stay hidden, a finished timer still opens it"
    } else {
        "The notch shows music, timers and more"
    };
    widgets::draw_row_labels(canvas, r, 120.0, "When closed", Some(idle_hint), design);
    let sw = widgets::measure_segmented(canvas, &["Notch", "Line"], true, design);
    widgets::draw_segmented(canvas, ui, "idle-style", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Notch", Action::SettingsSetIdleStyle(IdleStyle::Notch)), ("Line", Action::SettingsSetIdleStyle(IdleStyle::Line))], if d.idle_style == IdleStyle::Notch { 0 } else { 1 }, true, design);
    *y = card.bottom() + 16.0;

    // Focus
    widgets::draw_group_title(canvas, x, *y, w, "Focus mode", design);
    *y += 18.0;
    let card2 = Rect::new(x, *y, w, 96.0);
    widgets::draw_group_card(canvas, card2);
    let r = Rect::new(x, card2.y, w, 48.0);
    widgets::draw_row_labels(canvas, r, 50.0, "Focus mode", Some("Clicks pass through. Click the notch 3× quickly to toggle – or use the tray menu."), design);
    widgets::draw_switch(canvas, ui, "st:foc", r.right() - 42.0, r.cy() - 9.0, app.persisted.focus_mode, Action::SettingsToggleFocusMode);
    canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
    let r2 = Rect::new(x, r.bottom(), w, 48.0);
    let f_hint = if d.focus_style == FocusStyle::Line { "Just a thin line at the edge, no music etc." } else { "Half transparent, music etc. stay visible" };
    widgets::draw_row_labels(canvas, r2, 140.0, "Focus look", Some(f_hint), design);
    let sw = widgets::measure_segmented(canvas, &["Transparent", "Line"], true, design);
    widgets::draw_segmented(canvas, ui, "focus-style", r2.right() - 12.0 - sw, r2.cy() - 12.0, &[("Transparent", Action::SettingsSetFocusStyle(FocusStyle::Dim)), ("Line", Action::SettingsSetFocusStyle(FocusStyle::Line))], if d.focus_style == FocusStyle::Dim { 0 } else { 1 }, true, design);
    *y = card2.bottom() + 16.0;

    // Gaming
    widgets::draw_group_title(canvas, x, *y, w, "Gaming", design);
    *y += 18.0;
    let fps_err = app.system.fps_error.as_deref();
    let extra_fps = matches!(fps_err, Some("no-admin" | "relogin"));
    let card3 = Rect::new(x, *y, w, if extra_fps { 96.0 } else { 48.0 });
    widgets::draw_group_card(canvas, card3);
    let r = Rect::new(x, card3.y, w, 48.0);
    let sw = widgets::measure_segmented(canvas, &["Off", "In full screen", "Always"], true, design);
    widgets::draw_row_labels(canvas, r, sw + 16.0, "Gaming mode", Some("FPS and usage in the closed notch"), design);
    let g_idx = match s.gaming.mode { GamingMode::Off => 0, GamingMode::Fullscreen => 1, GamingMode::On => 2 };
    widgets::draw_segmented(canvas, ui, "gaming-mode", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Off", Action::SettingsSetGamingMode(GamingMode::Off)), ("In full screen", Action::SettingsSetGamingMode(GamingMode::Fullscreen)), ("Always", Action::SettingsSetGamingMode(GamingMode::On))], g_idx, true, design);
    if fps_err == Some("no-admin") {
        canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
        let r2 = Rect::new(x, r.bottom(), w, 48.0);
        let u_state = app.settings_ui.fps_unlock_state.as_str();
        let hint = match u_state {
            "busy" => "Please confirm the Windows prompt …",
            "ok" => "Unlocked – FPS are running",
            "relogin" => "Done – sign out and back in once, then FPS work",
            "cancelled" => "Cancelled",
            "failed" => "Didn't work – start Akari Notch once as administrator",
            _ => "One Windows prompt, never needs admin rights again",
        };
        widgets::draw_row_labels(canvas, r2, 90.0, "Unlock FPS", Some(hint), design);
        if matches!(u_state, "ok" | "relogin") {
            canvas.draw_icon(IconId::CheckCircle, IconWeight::Fill, r2.right() - 22.0, r2.cy(), 18.0, theme::GREEN);
        } else {
            let bw = widgets::measure_button(canvas, "Unlock", false, design);
            widgets::draw_button(canvas, ui, "st:fps-u", Rect::new(r2.right() - 12.0 - bw, r2.cy() - 14.0, bw, 28.0), "Unlock", None, false, u_state == "busy", design, Action::SettingsUnlockFps);
        }
    } else if fps_err == Some("relogin") {
        canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
        let r2 = Rect::new(x, r.bottom(), w, 48.0);
        widgets::draw_row_labels(canvas, r2, 40.0, "Unlock FPS", Some("Done – sign out and back in once, then FPS work"), design);
        canvas.draw_icon(IconId::SignOut, IconWeight::Bold, r2.right() - 22.0, r2.cy(), 18.0, theme::ORANGE);
    }
    *y = card3.bottom() + 16.0;

    // Privacy + Presentation
    widgets::draw_group_title(canvas, x, *y, w, "Privacy", design);
    *y += 18.0;
    let card4 = Rect::new(x, *y, w, 48.0);
    widgets::draw_group_card(canvas, card4);
    let r = Rect::new(x, card4.y, w, 48.0);
    widgets::draw_row_labels(canvas, r, 50.0, "Recording dots", Some("Green: microphone/camera in use · Red: screen is being recorded"), design);
    widgets::draw_switch(canvas, ui, "st:dots", r.right() - 42.0, r.cy() - 9.0, s.privacy_dots, Action::SettingsTogglePrivacyDots);
    *y = card4.bottom() + 16.0;

    widgets::draw_group_title(canvas, x, *y, w, "Presentation mode", design);
    *y += 18.0;
    let presenting = app.is_presenting();
    let rec = app.system.privacy.screen;
    let show_off_note = s.presentation.auto && rec && !presenting;
    let card5 = Rect::new(x, *y, w, if show_off_note { 144.0 } else { 96.0 });
    widgets::draw_group_card(canvas, card5);
    let r = Rect::new(x, card5.y, w, 48.0);
    let p_hint = if presenting && !s.presentation.manual { "On – screen recording detected" } else { "Hides clipboard, balances and vault" };
    widgets::draw_row_labels(canvas, r, 50.0, "Presentation mode", Some(p_hint), design);
    widgets::draw_switch(canvas, ui, "st:pres", r.right() - 42.0, r.cy() - 9.0, presenting, Action::SettingsTogglePresentation);
    canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
    let r2 = Rect::new(x, r.bottom(), w, 48.0);
    widgets::draw_row_labels(canvas, r2, 50.0, "Auto-enable on screen recording", Some("Teams, Discord, OBS … – turns off again afterwards"), design);
    widgets::draw_switch(canvas, ui, "st:presa", r2.right() - 42.0, r2.cy() - 9.0, s.presentation.auto, Action::SettingsTogglePresentationAuto);
    if show_off_note {
        canvas.fill_rect(Rect::new(x, r2.bottom(), w, 1.0), theme::SEPARATOR);
        widgets::draw_row_labels(canvas, Rect::new(x, r2.bottom(), w, 48.0), 12.0, "Off for this recording", Some("Turns on again next time"), design);
    }
    *y = card5.bottom() + 24.0;
}

fn draw_tools(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    widgets::draw_group_title(canvas, x, *y, w, "Tools", design);
    *y += 18.0;
    let tools = app.persisted.settings.tools.clone();
    let row_h = 36.0;
    let card = Rect::new(x, *y, w, tools.len() as f32 * row_h);
    widgets::draw_group_card(canvas, card);

    for (i, tool) in tools.iter().enumerate() {
        let tab = find_tab(&tool.id);
        let ry = card.y + i as f32 * row_h;
        let rr = Rect::new(x, ry, w, row_h);
        if i + 1 < tools.len() {
            canvas.fill_rect(Rect::new(x, rr.bottom() - 1.0, w, 1.0), theme::SEPARATOR);
        }
        let dragging = app.settings_ui.tool_drag_id.as_deref() == Some(tool.id.as_str());
        if dragging {
            canvas.fill_rrect(rr, 10.0, theme::ELEVATED);
        }
        canvas.draw_icon(IconId::DotsSixVertical, IconWeight::Bold, rr.x + 14.5, rr.cy(), 13.0, if ui.hovered_in_rect(rr) { theme::LABEL_3 } else { theme::LABEL_4 });
        canvas.draw_icon(tab.icon, IconWeight::Bold, rr.x + 36.0, rr.cy(), 15.0, if tool.enabled { theme::LABEL_2 } else { theme::LABEL_4 });
        canvas.draw_text(tab.label, Rect::new(rr.x + 54.0, rr.y, rr.w - 108.0, rr.h), theme::body(design), if tool.enabled { theme::LABEL } else { theme::LABEL_3 }, Align::Left, VAlign::Middle);
        ui.push_hit(HitZone {
            id: format!("tl:drag:{}", tool.id),
            rect: Rect::new(rr.x, rr.y, rr.w - 50.0, rr.h),
            kind: HitKind::ToolReorderRow(tool.id.clone()),
            cursor: if dragging { CursorKind::Grabbing } else { CursorKind::Grab },
            tooltip: None,
            interactive: true,
            layer: 1,
        });
        widgets::draw_switch(canvas, ui, &format!("tl:sw:{}", tool.id), rr.right() - 42.0, rr.cy() - 9.0, tool.enabled, Action::SettingsToggleTool(tool.id.clone()));
    }
    *y = card.bottom() + 24.0;
}

fn draw_options(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    let s = app.persisted.settings.clone();
    // Media
    widgets::draw_group_title(canvas, x, *y, w, "Media", design);
    *y += 18.0;
    let card = Rect::new(x, *y, w, 40.0);
    widgets::draw_group_card(canvas, card);
    widgets::draw_row_labels(canvas, card, 50.0, "Show lyrics (lrclib.net)", None, design);
    widgets::draw_switch(canvas, ui, "st:lyr", card.right() - 42.0, card.cy() - 9.0, s.show_lyrics, Action::SettingsToggleLyrics);
    *y = card.bottom() + 16.0;

    // Weather
    widgets::draw_group_title(canvas, x, *y, w, "Weather", design);
    *y += 18.0;
    let search_h = if app.settings_ui.weather_searching { 148.0 } else { 0.0 };
    let card2 = Rect::new(x, *y, w, 128.0 + search_h);
    widgets::draw_group_card(canvas, card2);
    let r = Rect::new(x, card2.y, w, 48.0);
    let is_auto = s.weather.as_ref().is_none_or(|p| p.auto);
    widgets::draw_row_labels(canvas, r, 150.0, "Location", if is_auto { Some("Approximate, from your IP address") } else { None }, design);
    let sw = widgets::measure_segmented(canvas, &["Automatic", "Manual"], true, design);
    widgets::draw_segmented(canvas, ui, "weather-mode", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Automatic", Action::SettingsWeatherMode(true)), ("Manual", Action::SettingsWeatherMode(false))], if is_auto { 0 } else { 1 }, true, design);
    canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
    let r2 = Rect::new(x, r.bottom(), w, 40.0);
    widgets::draw_row_labels(canvas, r2, 100.0, "Unit", None, design);
    let sw = widgets::measure_segmented(canvas, &["°C", "°F"], true, design);
    widgets::draw_segmented(canvas, ui, "temp-unit", r2.right() - 12.0 - sw, r2.cy() - 12.0, &[("°C", Action::SettingsTempUnit(TempUnit::C)), ("°F", Action::SettingsTempUnit(TempUnit::F))], if s.units.temp == TempUnit::C { 0 } else { 1 }, true, design);
    canvas.fill_rect(Rect::new(x, r2.bottom(), w, 1.0), theme::SEPARATOR);
    let r3 = Rect::new(x, r2.bottom(), w, 40.0);
    widgets::draw_row_labels(canvas, r3, 140.0, "City", None, design);
    let city_lbl = s.weather.as_ref().map(|p| p.name.as_str()).unwrap_or("Detecting …");
    let bw = widgets::measure_button(canvas, city_lbl, false, design).min((r3.w - 90.0).max(60.0));
    widgets::draw_button(canvas, ui, "st:city", Rect::new(r3.right() - 12.0 - bw, r3.cy() - 14.0, bw, 28.0), city_lbl, None, false, false, design, Action::SettingsWeatherToggleCity);
    if app.settings_ui.weather_searching {
        crate::views::weather::draw_place_search(canvas, ui, app, Rect::new(x + 8.0, r3.bottom() + 4.0, w - 16.0, 140.0), true, true);
    }
    *y = card2.bottom() + 16.0;

    // Timer alarm
    widgets::draw_group_title(canvas, x, *y, w, "Timer alarm", design);
    *y += 18.0;
    let card3 = Rect::new(x, *y, w, 128.0);
    widgets::draw_group_card(canvas, card3);
    let r = Rect::new(x, card3.y, w, 40.0);
    widgets::draw_row_labels(canvas, r, 190.0, "Alarm sound", None, design);
    let prev_r = Rect::new(r.right() - 190.0, r.cy() - 14.0, 28.0, 28.0);
    let previewing = app.settings_ui.alarm_preview_until.is_some_and(|u| u > Instant::now());
    canvas.fill_circle(prev_r.cx(), prev_r.cy(), 14.0, if ui.is_hovered("st:aprev") { theme::FILL_3 } else { theme::FILL_2 });
    canvas.draw_icon(if previewing { IconId::Stop } else { IconId::Play }, IconWeight::Fill, prev_r.cx(), prev_r.cy(), 11.0, theme::LABEL);
    ui.click_tip("st:aprev", prev_r, Action::SettingsAlarmPreviewToggle, if previewing { "Stop" } else { "Preview" });
    widgets::draw_select_trigger(canvas, ui, "st:asnd", Rect::new(prev_r.right() + 6.0, r.cy() - 14.0, 144.0, 28.0), s.alarm.sound.label(), design, Action::SettingsAlarmSelectOpen);
    canvas.fill_rect(Rect::new(x, r.bottom(), w, 1.0), theme::SEPARATOR);
    let r2 = Rect::new(x, r.bottom(), w, 40.0);
    widgets::draw_row_labels(canvas, r2, 220.0, "Volume", None, design);
    let pct = (s.alarm.volume * 100.0).round() as i32;
    widgets::draw_slider(canvas, ui, "st:avol", Rect::new(r2.right() - 220.0, r2.cy() - 10.0, 168.0, 20.0), pct as f32, 5.0, 100.0, 5.0, SliderTarget::AlarmVolume);
    canvas.draw_text(&format!("{pct}"), Rect::new(r2.right() - 44.0, r2.y, 32.0, 40.0), theme::caption(design).tabular(), theme::LABEL_2, Align::Right, VAlign::Middle);
    canvas.fill_rect(Rect::new(x, r2.bottom(), w, 1.0), theme::SEPARATOR);
    let r3 = Rect::new(x, r2.bottom(), w, 48.0);
    let dur_opts = [
        ("1×", Action::SettingsAlarmDuration(0)),
        ("5 s", Action::SettingsAlarmDuration(5)),
        ("15 s", Action::SettingsAlarmDuration(15)),
        ("30 s", Action::SettingsAlarmDuration(30)),
        ("Until stopped", Action::SettingsAlarmDuration(-1)),
    ];
    let sw = widgets::measure_segmented(canvas, &["1×", "5 s", "15 s", "30 s", "Until stopped"], true, design);
    widgets::draw_row_labels(canvas, r3, sw + 16.0, "Duration", Some("How long the alarm rings"), design);
    let d_idx = match s.alarm.duration { 0 => 0, 5 => 1, 15 => 2, 30 => 3, _ => 4 };
    widgets::draw_segmented(canvas, ui, "alarm-duration", r3.right() - 12.0 - sw, r3.cy() - 12.0, &dur_opts, d_idx, true, design);
    *y = card3.bottom() + 16.0;

    // Vault Settings
    draw_vault_settings(canvas, ui, app, x, y, w, design);
}

fn draw_vault_settings(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    widgets::draw_group_title(canvas, x, *y, w, "Vault", design);
    *y += 18.0;
    let Some(st) = app.vault.status.clone() else { return };
    if st.unreadable {
        let card = Rect::new(x, *y, w, 48.0);
        widgets::draw_group_card(canvas, card);
        let confirming = app.vault.settings_confirm_reset_at.is_some_and(|u| u > Instant::now());
        let lbl = if confirming { "Really delete everything?" } else { "Reset" };
        let bw = widgets::measure_button(canvas, lbl, false, design);
        widgets::draw_row_labels(canvas, card, bw + 20.0, "Vault can't be read", Some("Resetting deletes every entry"), design);
        widgets::draw_button(canvas, ui, "sv:rst", Rect::new(card.right() - 12.0 - bw, card.cy() - 14.0, bw, 28.0), lbl, None, false, false, design, Action::SettingsVaultReset);
        *y = card.bottom() + 24.0;
        return;
    }
    if !st.has_pin {
        let card = Rect::new(x, *y, w, 48.0);
        widgets::draw_group_card(canvas, card);
        widgets::draw_row_labels(canvas, card, 90.0, "Passwords & 2FA", Some("Not set up yet"), design);
        let bw = widgets::measure_button(canvas, "Set up", false, design);
        widgets::draw_button(canvas, ui, "sv:setup", Rect::new(card.right() - 12.0 - bw, card.cy() - 14.0, bw, 28.0), "Set up", None, false, false, design, Action::SettingsVaultSetup);
        *y = card.bottom() + 24.0;
        return;
    }

    let show_hello = app.vault.hello_supported;
    let show_pin_opts = !st.hello;
    let flow_h = if app.vault.settings_pin_step.is_some() { 104.0 } else { 0.0 };
    let h = (if show_hello { 48.0 } else { 0.0 }) + (if show_pin_opts { 40.0 + 48.0 + 48.0 } else { 0.0 }) + 48.0 + flow_h;
    let card = Rect::new(x, *y, w, h);
    widgets::draw_group_card(canvas, card);
    let mut ry = card.y;

    if show_hello {
        let r = Rect::new(x, ry, w, 48.0);
        let hint = if st.hello { "Replaces the PIN. If Windows Hello is reset, the entries are lost." } else { "Face, finger or Windows PIN instead of the vault PIN" };
        widgets::draw_row_labels(canvas, r, 50.0, "Windows Hello", Some(hint), design);
        widgets::draw_switch(canvas, ui, "sv:hello", r.right() - 42.0, r.cy() - 9.0, st.hello, Action::SettingsVaultToggleHello);
        ry += 48.0;
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    }
    if show_pin_opts {
        let r = Rect::new(x, ry, w, 40.0);
        widgets::draw_row_labels(canvas, r, 50.0, "PIN for passwords", None, design);
        widgets::draw_switch(canvas, ui, "sv:ppw", r.right() - 42.0, r.cy() - 9.0, st.pin_passwords, Action::SettingsVaultTogglePinPw);
        ry += 40.0;
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
        let r2 = Rect::new(x, ry, w, 48.0);
        widgets::draw_row_labels(canvas, r2, 50.0, "PIN for 2FA codes", Some("Before showing and copying"), design);
        widgets::draw_switch(canvas, ui, "sv:ptotp", r2.right() - 42.0, r2.cy() - 9.0, st.pin_totp, Action::SettingsVaultTogglePinTotp);
        ry += 48.0;
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
        let r3 = Rect::new(x, ry, w, 48.0);
        widgets::draw_row_labels(canvas, r3, 90.0, "Change PIN", app.vault.settings_pin_notice.as_deref(), design);
        let bw = widgets::measure_button(canvas, "Change", false, design);
        widgets::draw_button(canvas, ui, "sv:chg", Rect::new(r3.right() - 12.0 - bw, r3.cy() - 14.0, bw, 28.0), "Change", None, false, false, design, Action::SettingsVaultChangePin);
        ry += 48.0;
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    }
    let r_rst = Rect::new(x, ry, w, 48.0);
    let hint = if st.hello { "Deletes every entry." } else { "Forgot the PIN? Deletes every entry." };
    widgets::draw_row_labels(canvas, r_rst, 160.0, "Reset vault", Some(hint), design);
    let confirming = app.vault.settings_confirm_reset_at.is_some_and(|u| u > Instant::now());
    let lbl = if confirming { "Really delete everything?" } else { "Reset" };
    let bw = widgets::measure_button(canvas, lbl, false, design);
    widgets::draw_button(canvas, ui, "sv:rst", Rect::new(r_rst.right() - 12.0 - bw, r_rst.cy() - 14.0, bw, 28.0), lbl, None, false, false, design, Action::SettingsVaultReset);
    ry += 48.0;

    if let Some(step) = app.vault.settings_pin_step {
        let title = match step {
            VaultSettingsPinStep::Unlock => "Enter current PIN",
            VaultSettingsPinStep::NewPin => "New PIN",
            VaultSettingsPinStep::ConfirmPin => "Confirm new PIN",
        };
        crate::views::vault::draw_pin_screen(canvas, ui, app, Rect::new(x, ry, w, flow_h), title, step != VaultSettingsPinStep::Unlock, true, true, design);
    }
    *y = card.bottom() + 24.0;
}

fn draw_ai(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    let s = app.persisted.settings.clone();
    let prov = s.ask.provider;
    let is_custom = prov == AskProvider::Custom;
    widgets::draw_group_title(canvas, x, *y, w, "AI chat", design);
    *y += 18.0;
    let card = Rect::new(x, *y, w, 176.0 + if is_custom { 48.0 } else { 0.0 });
    widgets::draw_group_card(canvas, card);
    let mut ry = card.y;

    let r = Rect::new(x, ry, w, 40.0);
    let p_opts = [
        ("OpenRouter", Action::SettingsAskProvider(AskProvider::Openrouter)),
        ("ChatGPT", Action::SettingsAskProvider(AskProvider::Openai)),
        ("Claude", Action::SettingsAskProvider(AskProvider::Anthropic)),
        ("Custom", Action::SettingsAskProvider(AskProvider::Custom)),
    ];
    let sw = widgets::measure_segmented(canvas, &["OpenRouter", "ChatGPT", "Claude", "Custom"], true, design);
    widgets::draw_row_labels(canvas, r, sw + 16.0, "Provider", None, design);
    let p_idx = AskProvider::ALL.iter().position(|&p| p == prov).unwrap_or(0);
    widgets::draw_segmented(canvas, ui, "ask-provider", r.right() - 12.0 - sw, r.cy() - 12.0, &p_opts, p_idx, true, design);
    ry += 40.0;

    if is_custom {
        canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
        let r = Rect::new(x, ry, w, 48.0);
        widgets::draw_row_labels(canvas, r, 220.0, "Base URL", Some("OpenAI-compatible, usually ends with /v1"), design);
        widgets::draw_text_field(canvas, ui, "st:ask-url", Rect::new(r.right() - 220.0, r.cy() - 14.0, 208.0, 28.0), &mut app.settings_ui.ask_base_url, "https://…/v1", false, true, design, 1);
        ry += 48.0;
    }

    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    draw_secret_row(canvas, ui, app, Rect::new(x, ry, w, 40.0), prov.secret_name(), "API key", None, design);
    ry += 40.0;

    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    let r = Rect::new(x, ry, w, 48.0);
    widgets::draw_row_labels(canvas, r, 220.0, "Model", (prov == AskProvider::Openrouter).then_some("Model ID from openrouter.ai/models"), design);
    widgets::draw_text_field(canvas, ui, "st:ask-mod", Rect::new(r.right() - 220.0, r.cy() - 14.0, 208.0, 28.0), &mut app.settings_ui.ask_model, prov.model_hint(), false, true, design, 1);
    ry += 48.0;

    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    let r = Rect::new(x, ry, w, 48.0);
    let e_opts = [
        ("Low", Action::SettingsAskEffort(AskEffort::Low)),
        ("Medium", Action::SettingsAskEffort(AskEffort::Medium)),
        ("High", Action::SettingsAskEffort(AskEffort::High)),
        ("XHigh", Action::SettingsAskEffort(AskEffort::Xhigh)),
    ];
    let sw = widgets::measure_segmented(canvas, &["Low", "Medium", "High", "XHigh"], true, design);
    widgets::draw_row_labels(canvas, r, sw + 16.0, "Effort", Some("How thoroughly the model thinks"), design);
    let e_idx = AskEffort::ALL.iter().position(|&e| e == s.ask.config(prov).effort).unwrap_or(1);
    widgets::draw_segmented(canvas, ui, "ask-effort-settings", r.right() - 12.0 - sw, r.cy() - 12.0, &e_opts, e_idx, true, design);
    *y = card.bottom() + 16.0;

    // AI Usage providers
    widgets::draw_group_title(canvas, x, *y, w, "AI usage", design);
    *y += 18.0;
    let u = &s.usage;
    let sources: [(&str, IconId, &str, &str, Option<bool>); 5] = [
        ("claude", IconId::BrandClaude, "Claude", "Via your Claude Code sign-in", Some(u.claude)),
        ("codex", IconId::BrandCodex, "ChatGPT", "Via your Codex CLI sign-in", Some(u.codex)),
        ("gemini", IconId::BrandGemini, "Gemini", "Via your Gemini CLI sign-in", Some(u.gemini)),
        ("cursor", IconId::BrandCursor, "Cursor", "Via your Cursor app sign-in", Some(u.cursor)),
        ("grok", IconId::BrandGrok, "Grok", "xAI offers no way to read plan limits", None),
    ];
    let card2 = Rect::new(x, *y, w, 5.0 * 48.0);
    widgets::draw_group_card(canvas, card2);
    for (i, (id, ic, name, hint, enabled)) in sources.iter().enumerate() {
        let rr = Rect::new(x, card2.y + i as f32 * 48.0, w, 48.0);
        if i + 1 < 5 { canvas.fill_rect(Rect::new(x, rr.bottom() - 1.0, w, 1.0), theme::SEPARATOR); }
        let col = if enabled.is_some() { theme::LABEL } else { theme::LABEL_3 };
        canvas.draw_icon(*ic, IconWeight::Fill, rr.x + 19.0, rr.y + 15.0, 14.0, col);
        canvas.draw_text(name, Rect::new(rr.x + 34.0, rr.y + 6.0, 220.0, 18.0), theme::body(design), col, Align::Left, VAlign::Middle);
        canvas.draw_text(hint, Rect::new(rr.x + 12.0, rr.y + 24.0, rr.w - 110.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        if let Some(on) = enabled {
            widgets::draw_switch(canvas, ui, &format!("su:{id}"), rr.right() - 42.0, rr.cy() - 9.0, *on, Action::SettingsUsageToggle((*id).into()));
        } else {
            canvas.draw_text("Not available", Rect::new(rr.right() - 100.0, rr.y, 88.0, rr.h), theme::caption(design), theme::LABEL_4, Align::Right, VAlign::Middle);
        }
    }
    *y = card2.bottom() + 12.0;
    draw_keys_note(canvas, x, *y, w, design);
    *y += 28.0;
}

fn draw_accounts(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, x: f32, y: &mut f32, w: f32, design: DesignMode) {
    let s = app.persisted.settings.clone();
    // Discord
    widgets::draw_group_title(canvas, x, *y, w, "Discord", design);
    *y += 18.0;
    let card = Rect::new(x, *y, w, 168.0);
    widgets::draw_group_card(canvas, card);
    let mut ry = card.y;

    let r = Rect::new(x, ry, w, 40.0);
    let status_lbl = match app.snapshots.discord.status.as_str() {
        "off" => "Off – turn on the “Discord” tool",
        "no-config" => "Client ID and secret missing",
        "no-client" => "Discord isn't running",
        "connecting" => "Connecting …",
        "authorizing" => "Confirm in Discord",
        "ready" => "Connected",
        _ => "Error",
    };
    widgets::draw_row_labels(canvas, r, 210.0, "Status", app.snapshots.discord.error.as_deref(), design);
    canvas.draw_text(status_lbl, Rect::new(r.right() - 210.0, r.y, 198.0, r.h), theme::caption(design), if app.snapshots.discord.status == "ready" { theme::GREEN } else { theme::LABEL_2 }, Align::Right, VAlign::Middle);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);

    let r2 = Rect::new(x, ry, w, 40.0);
    let dirty = app.settings_ui.discord_client_id.text.trim() != s.discord.client_id;
    let save_w = if dirty { 60.0 } else { 0.0 };
    widgets::draw_row_labels(canvas, r2, 178.0 + save_w, "Client ID", None, design);
    widgets::draw_text_field(canvas, ui, "st:dc-id", Rect::new(r2.right() - 172.0 - save_w, r2.cy() - 14.0, 160.0, 28.0), &mut app.settings_ui.discord_client_id, "123456789012345678", false, true, design, 1);
    if dirty {
        widgets::draw_button(canvas, ui, "st:dc-sv", Rect::new(r2.right() - 62.0, r2.cy() - 14.0, 50.0, 28.0), "Save", None, false, false, design, Action::SettingsDiscordSaveClientId);
    }
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    draw_secret_row(canvas, ui, app, Rect::new(x, ry, w, 40.0), "discord.secret", "Client secret", None, design);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    canvas.draw_text("discord.com/developers → New Application → OAuth2: copy client ID and secret, add http://localhost under Redirects and save.", Rect::new(x + 12.0, ry + 8.0, w - 24.0, 32.0), theme::caption(design).wrap(), theme::LABEL_3, Align::Left, VAlign::Top);
    *y = card.bottom() + 16.0;

    // Trading 212
    widgets::draw_group_title(canvas, x, *y, w, "Trading 212", design);
    *y += 18.0;
    let card2 = Rect::new(x, *y, w, 176.0);
    widgets::draw_group_card(canvas, card2);
    let mut ry = card2.y;
    let r = Rect::new(x, ry, w, 40.0);
    widgets::draw_row_labels(canvas, r, 110.0, "Account", None, design);
    let sw = widgets::measure_segmented(canvas, &["Live", "Demo"], true, design);
    widgets::draw_segmented(canvas, ui, "t212-env", r.right() - 12.0 - sw, r.cy() - 12.0, &[("Live", Action::SettingsTradingEnv(TradingEnv::Live)), ("Demo", Action::SettingsTradingEnv(TradingEnv::Demo))], if s.trading.env == TradingEnv::Live { 0 } else { 1 }, true, design);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    draw_secret_row(canvas, ui, app, Rect::new(x, ry, w, 40.0), "t212.key", "API key", None, design);
    ry += 40.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    draw_secret_row(canvas, ui, app, Rect::new(x, ry, w, 48.0), "t212.secret", "API secret", Some("Only shown once when created"), design);
    ry += 48.0;
    canvas.fill_rect(Rect::new(x, ry, w, 1.0), theme::SEPARATOR);
    canvas.draw_text("In Trading 212: Settings → API (Beta) → create key. Permissions: account data and portfolio – read-only.", Rect::new(x + 12.0, ry + 8.0, w - 24.0, 32.0), theme::caption(design).wrap(), theme::LABEL_3, Align::Left, VAlign::Top);
    *y = card2.bottom() + 12.0;
    draw_keys_note(canvas, x, *y, w, design);
    *y += 28.0;
}

#[allow(clippy::too_many_arguments)]
fn draw_secret_row(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect, name: &str, label: &str, hint: Option<&str>, design: DesignMode) {
    let stored = app.settings_ui.secret_has.get(name).copied().unwrap_or(false);
    let saved_flash = app.settings_ui.secret_saved_until.get(name).is_some_and(|u| *u > Instant::now());
    let revealed = app.settings_ui.secret_reveal.contains(name);
    let buf = app.settings_ui.secret_buf.entry(name.to_string()).or_default();
    let has_val = !buf.text.is_empty();
    let btn_w = if has_val || stored { 62.0 } else { 0.0 };
    widgets::draw_row_labels(canvas, rect, 198.0 + btn_w, label, hint, design);
    let field_x = rect.right() - 172.0 - btn_w;
    if saved_flash || (stored && !has_val) {
        canvas.draw_icon(IconId::CheckCircle, IconWeight::Fill, field_x - 13.0, rect.cy(), 14.0, theme::GREEN);
    }
    let id = format!("sec:{name}");
    widgets::draw_text_field(canvas, ui, &id, Rect::new(field_x, rect.cy() - 14.0, 160.0, 28.0), buf, if stored { "Saved" } else { "Paste" }, true, revealed, design, 1);
    if has_val || stored {
        let lbl = if has_val { "Save" } else { "Delete" };
        let bw = widgets::measure_button(canvas, lbl, false, design);
        widgets::draw_button(canvas, ui, &format!("secbtn:{name}"), Rect::new(rect.right() - 12.0 - bw, rect.cy() - 14.0, bw, 28.0), lbl, None, false, false, design, Action::SettingsSecretSaveOrDelete(name.to_string()));
    }
}

fn draw_keys_note(canvas: &mut Canvas<'_>, x: f32, y: f32, w: f32, design: DesignMode) {
    canvas.draw_icon(IconId::LockSimple, IconWeight::Bold, x + 17.5, y + 7.5, 11.0, theme::LABEL_4);
    canvas.draw_text("Keys are stored in Windows Credential Manager. Everything stays on this PC.", Rect::new(x + 28.0, y, w - 36.0, 16.0), theme::caption(design), theme::LABEL_4, Align::Left, VAlign::Middle);
}

#[cfg(test)]
mod batch2_settings_tests {
    use super::measure_page_height_for;

    #[test]
    fn settings_page_heights_fit_all_cards() {
        assert_eq!(measure_page_height_for("general", true, false, false, false, false, 0, false, false, false, false, false, false), 370.0);
        assert_eq!(measure_page_height_for("general", false, false, false, false, false, 0, false, false, false, false, false, false), 330.0);
        assert_eq!(measure_page_height_for("display", false, false, false, false, false, 0, false, false, false, false, false, false), 562.0);
        assert_eq!(measure_page_height_for("display", false, true, true, true, true, 0, false, false, false, false, false, false), 746.0);
        assert_eq!(measure_page_height_for("tools", false, false, false, false, false, 10, false, false, false, false, false, false), 402.0);
        assert_eq!(measure_page_height_for("options", false, false, false, false, false, 0, false, true, false, true, false, false), 624.0);
        assert_eq!(measure_page_height_for("options", false, false, false, false, false, 0, true, true, true, true, true, false), 924.0);
        assert_eq!(measure_page_height_for("ai", false, false, false, false, false, 0, false, false, false, false, false, false), 508.0);
        assert_eq!(measure_page_height_for("ai", false, false, false, false, false, 0, false, false, false, false, false, true), 556.0);
        assert_eq!(measure_page_height_for("accounts", false, false, false, false, false, 0, false, false, false, false, false, false), 436.0);
    }
}
