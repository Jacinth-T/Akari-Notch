use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, Rect, VAlign};
use crate::state::{format, now_ms};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};

fn brand_icon(id: &str) -> (IconId, &'static str) {
    match id {
        "claude" => (IconId::BrandClaude, "Claude"),
        "codex" => (IconId::BrandCodex, "ChatGPT"),
        "gemini" => (IconId::BrandGemini, "Gemini"),
        "cursor" => (IconId::BrandCursor, "Cursor"),
        _ => (IconId::Sparkle, "AI"),
    }
}

fn window_label(kind: &str) -> &str {
    match kind {
        "session" => "Session",
        "weekly" => "Week",
        "weekly-opus" => "Week · Opus",
        "weekly-sonnet" => "Week · Sonnet",
        "daily" => "Today",
        "monthly" => "Month",
        s if s.starts_with("model:") => &s[6..],
        other => other,
    }
}

fn error_label(code: &str) -> &'static str {
    match code {
        "not-found" => "Not found on this PC",
        "not-signed-in" => "Not signed in",
        "expired" => "Sign-in expired – open the app briefly",
        "rate-limited" => "Rate-limited – retrying in a few minutes",
        "offline" => "No connection",
        _ => "Fetch failed",
    }
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let u = &app.persisted.settings.usage;
    let mut enabled: Vec<&'static str> = Vec::new();
    if u.claude { enabled.push("claude"); }
    if u.codex { enabled.push("codex"); }
    if u.gemini { enabled.push("gemini"); }
    if u.cursor { enabled.push("cursor"); }

    if enabled.is_empty() {
        widgets::draw_empty(
            canvas, ui, rect, IconId::Gauge,
            "No providers enabled",
            Some("Choose in Settings which AI plans to show."),
            Some(("Choose providers", None, false, Action::OpenSettingsSection("usage".into()))),
            design,
        );
        return;
    }

    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 12.0);
    let gap = 8.0;
    let card_w = ((body.w - gap * (enabled.len() as f32 - 1.0)) / enabled.len() as f32).max(168.0);
    let total_w = card_w * enabled.len() as f32 + gap * (enabled.len().saturating_sub(1)) as f32;
    let max_scroll = (total_w - body.w).max(0.0);
    app.usage.scroll_x = app.usage.scroll_x.clamp(0.0, max_scroll);
    ui.scroll_area("usage", body, max_scroll, true);

    let now = now_ms() as i64;
    canvas.with_clip(body, |c| {
        for (i, pid) in enabled.iter().enumerate() {
            let cx = body.x + i as f32 * (card_w + gap) - app.usage.scroll_x;
            let cr = Rect::new(cx, body.y, card_w, body.h);
            c.fill_rrect(cr, 14.0, theme::FILL_1);
            let inner = cr.inset(12.0, 10.0);
            let (ic, name) = brand_icon(pid);
            let prov = app.usage.providers.iter().find(|p| p.id == *pid);

            // Header: logo + name + optional plan pill
            c.draw_icon(ic, crate::gfx::IconWeight::Fill, inner.x + 7.0, inner.y + 9.0, 14.0, theme::LABEL);
            let nm_st = theme::heading_footnote(design);
            let (nw, _) = c.measure_text(name, nm_st, 100.0);
            c.draw_text(name, Rect::new(inner.x + 20.0, inner.y, nw + 2.0, 18.0), nm_st, theme::LABEL, Align::Left, VAlign::Middle);
            if let Some(plan) = prov.and_then(|p| p.plan.as_deref()).filter(|s| !s.is_empty()) {
                let px = inner.x + 26.0 + nw;
                let pw = (inner.right() - px).max(0.0);
                if pw > 20.0 {
                    let (tw, _) = c.measure_text(plan, theme::caption(design), pw - 12.0);
                    let bw = (tw + 12.0).min(pw);
                    let pr = Rect::new(px, inner.y + 1.0, bw, 16.0);
                    c.fill_rrect(pr, 8.0, theme::FILL_2);
                    c.draw_text(plan, pr.inset(6.0, 0.0), theme::caption(design), theme::LABEL_2, Align::Center, VAlign::Middle);
                }
            }

            let mut y = inner.y + 26.0;
            match prov {
                None => {
                    let t = app.ui.anim_time;
                    widgets::draw_skeleton(c, Rect::new(inner.x, y, inner.w, 12.0), t);
                    widgets::draw_skeleton(c, Rect::new(inner.x, y + 20.0, inner.w * 0.75, 12.0), t);
                }
                Some(p) if p.windows.is_empty() => {
                    let err_txt = p.error.as_deref().map(error_label).unwrap_or("No data");
                    c.draw_icon(IconId::WarningCircle, crate::gfx::IconWeight::Bold, inner.x + 7.0, y + 8.0, 14.0, theme::LABEL_3);
                    c.draw_text(err_txt, Rect::new(inner.x + 20.0, y, inner.w - 20.0, 36.0), theme::caption(design).wrap(), theme::LABEL_3, Align::Left, VAlign::Top);
                }
                Some(p) => {
                    for w in &p.windows {
                        if y + 38.0 > inner.bottom() - 18.0 { break; }
                        let used = w.used_percent.clamp(0.0, 100.0) as f32;
                        c.draw_text(window_label(&w.kind), Rect::new(inner.x, y, inner.w - 40.0, 14.0), theme::caption(design), theme::LABEL_2, Align::Left, VAlign::Middle);
                        c.draw_text(&format!("{} %", used.round() as i32), Rect::new(inner.right() - 40.0, y, 40.0, 14.0), theme::caption(design).weight(600).tabular(), theme::LABEL, Align::Right, VAlign::Middle);
                        let bar_r = Rect::new(inner.x, y + 17.0, inner.w, 5.0);
                        c.fill_rrect(bar_r, 2.5, theme::FILL_2);
                        if used > 0.2 {
                            c.fill_rrect(Rect::new(bar_r.x, bar_r.y, (bar_r.w * used / 100.0).max(5.0), 5.0), 2.5, theme::usage_color(used));
                        }
                        if let Some(ra) = w.resets_at {
                            c.draw_text(&format::format_in(ra as i64 - now), Rect::new(inner.x, y + 25.0, inner.w * 0.55, 14.0), theme::caption(design).tabular(), theme::LABEL_3, Align::Left, VAlign::Middle);
                        }
                        let left_col = if used >= 95.0 { theme::RED } else { theme::LABEL_3 };
                        c.draw_text(&format!("{} % left", (100.0 - used).round() as i32), Rect::new(inner.x + inner.w * 0.5, y + 25.0, inner.w * 0.5, 14.0), theme::caption(design).tabular(), left_col, Align::Right, VAlign::Middle);
                        y += 46.0;
                    }
                }
            }

            if let Some(p) = prov {
                let ago = format::format_ago(now - p.updated_at as i64);
                let foot = if p.error.is_some() { format!("As of {ago}") } else { ago };
                c.draw_text(&foot, Rect::new(inner.x, inner.bottom() - 14.0, inner.w, 14.0), theme::caption(design), theme::LABEL_4, Align::Left, VAlign::Bottom);
            }
        }
    });
}
