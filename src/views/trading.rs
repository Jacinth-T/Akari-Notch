use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, Rect, VAlign};
use crate::state::format;
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};

const MASK: &str = "••••••";

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let body = Rect::new(rect.x + 20.0, rect.y + 4.0, rect.w - 40.0, rect.h - 12.0);
    let presenting = app.is_presenting();

    let Some(data) = app.trading.data.clone() else {
        if let Some(err) = app.trading.error.as_deref() {
            if err == "no-key" {
                widgets::draw_empty(
                    canvas, ui, rect, IconId::Key,
                    "Connect Trading 212",
                    Some("Create an API key in Trading 212 (Settings → API), permissions: Account + Portfolio."),
                    Some(("Add key", None, true, Action::OpenSettingsSection("trading".into()))),
                    design,
                );
            } else {
                let (title, msg, is_key) = match err {
                    "unauthorized" => ("Check access", "Invalid key – please enter it again.".to_string(), true),
                    "forbidden" => ("Check access", "The key lacks permissions. Needed: account data and portfolio.".to_string(), true),
                    s if s.starts_with("network:") => ("Portfolio unavailable", format!("No connection to Trading 212 ({}).", &s[8..]), false),
                    other => ("Portfolio unavailable", other.to_string(), false),
                };
                widgets::draw_empty(
                    canvas, ui, rect, if is_key { IconId::Key } else { IconId::WarningCircle },
                    title,
                    Some(&msg),
                    Some(("Reload", Some(IconId::Depot), true, Action::TradingRefresh)),
                    design,
                );
            }
        } else {
            let t = app.ui.anim_time;
            widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 4.0, 176.0, 32.0), t);
            widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 44.0, 128.0, 12.0), t);
            widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 72.0, body.w, 40.0), t);
            widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 120.0, body.w, 32.0), t);
            widgets::draw_skeleton(canvas, Rect::new(body.x, body.y + 160.0, body.w, 32.0), t);
        }
        return;
    };

    let cur = &data.currency;
    let money = |v: f64, signed: bool| -> String {
        if presenting { MASK.into() } else { format::format_money(v, cur, signed, false) }
    };
    let tone = |v: f64| -> Color {
        if v > 0.004 { theme::GREEN } else if v < -0.004 { theme::RED } else { theme::LABEL_3 }
    };

    let pnl_now = data.unrealized + data.realized;
    // Top row: Total value + daily change (left) & P/L Chart (right 210x56)
    let tot_s = money(data.total_value, false);
    canvas.draw_text(
        &tot_s,
        Rect::new(body.x, body.y, 260.0, 36.0),
        theme::body(design).size(30.0).lh(36.0).weight(600).tracking(-0.025).tabular(),
        theme::LABEL,
        Align::Left,
        VAlign::Middle,
    );

    if data.history.len() >= 2 {
        let prev = &data.history[data.history.len() - 2];
        let chg = pnl_now - prev.pnl;
        let pct_s = if presenting {
            String::new()
        } else if prev.value > 0.0 {
            format!(" ({})", format::format_percent((chg / prev.value) * 100.0, true))
        } else {
            String::new()
        };
        let line = format!("{}{pct_s} today", money(chg, true));
        canvas.draw_text(&line, Rect::new(body.x, body.y + 38.0, 260.0, 16.0), theme::footnote(design).weight(500).tabular(), tone(chg), Align::Left, VAlign::Middle);
    } else if data.intraday.len() >= 2 {
        let first = &data.intraday[0];
        let chg = pnl_now - first.pnl;
        let line = format!("{} since {}", money(chg, true), format::format_time_from_epoch_ms(first.t, app.persisted.settings.units.clock));
        canvas.draw_text(&line, Rect::new(body.x, body.y + 38.0, 260.0, 16.0), theme::footnote(design).weight(500).tabular(), tone(chg), Align::Left, VAlign::Middle);
    } else {
        canvas.draw_text("Daily change from the next refresh", Rect::new(body.x, body.y + 38.0, 260.0, 16.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    }

    // Series for range
    let range = app.persisted.trading_range.as_str();
    let series: Vec<f64> = match range {
        "7d" => data.history.iter().rev().take(8).rev().map(|s| s.pnl).collect(),
        "30d" => data.history.iter().rev().take(31).rev().map(|s| s.pnl).collect(),
        "all" => data.history.iter().map(|s| s.pnl).collect(),
        _ => {
            let mut v = Vec::new();
            if data.history.len() >= 2 && !data.intraday.is_empty() {
                v.push(data.history[data.history.len() - 2].pnl);
            }
            v.extend(data.intraday.iter().map(|p| p.pnl));
            v
        }
    };
    let chart_r = Rect::new(body.right() - 210.0, body.y + 2.0, 210.0, 56.0);
    if series.len() < 2 {
        canvas.draw_line(chart_r.x, chart_r.bottom() - 22.0, chart_r.right(), chart_r.bottom() - 22.0, 1.0, theme::FILL_3);
        canvas.draw_text("History builds up – recording from now on", Rect::new(chart_r.x, chart_r.bottom() - 16.0, chart_r.w, 16.0), theme::caption(design), theme::LABEL_3, Align::Right, VAlign::Middle);
    } else {
        let min_v = series.iter().copied().fold(f64::INFINITY, f64::min);
        let max_v = series.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = (max_v - min_v).max(1e-6);
        let pts: Vec<(f32, f32)> = series
            .iter()
            .enumerate()
            .map(|(i, &val)| {
                let x = chart_r.x + (i as f32 / (series.len() - 1) as f32) * chart_r.w;
                let y = chart_r.bottom() - 4.0 - (((val - min_v) / span) as f32) * (chart_r.h - 8.0);
                (x, y)
            })
            .collect();
        let delta = series.last().unwrap() - series.first().unwrap();
        let col = if delta >= 0.0 { theme::GREEN } else { theme::RED };
        canvas.fill_area_gradient(&pts, chart_r.bottom(), col.with_alpha(0.28), col.with_alpha(0.0));
        canvas.stroke_polyline(&pts, 1.75, col);
        let rng_lbl = match range { "7d" => "7D", "30d" => "30D", "all" => "All", _ => "1D" };
        canvas.draw_text(
            &format!("P/L {} · {rng_lbl}", money(delta, true)),
            Rect::new(chart_r.x, chart_r.bottom() + 2.0, chart_r.w, 14.0),
            theme::caption(design).tabular(),
            theme::LABEL_3,
            Align::Right,
            VAlign::Middle,
        );
    }

    // 4 Stats cards (grid 1fr 1fr 1.45fr 1fr)
    let st_y = body.y + 82.0;
    let gap = 6.0;
    let avail = body.w - gap * 3.0;
    let unit_w = avail / 4.45;
    let open_pct = if presenting {
        None
    } else if data.invested > 0.0 {
        Some(format::format_percent((data.unrealized / data.invested) * 100.0, true))
    } else {
        None
    };
    let cards: [(&str, f32, String, Option<String>, Color); 4] = [
        ("Cash", unit_w, money(data.cash, false), None, theme::LABEL),
        ("Invested", unit_w, money(data.invested, false), None, theme::LABEL),
        ("Open", unit_w * 1.45, money(data.unrealized, true), open_pct, tone(data.unrealized)),
        ("Realized", unit_w, money(data.realized, true), None, tone(data.realized)),
    ];
    let mut cx = body.x;
    for (lbl, cw, val, sub, vc) in cards {
        let cr = Rect::new(cx, st_y, cw, 44.0);
        canvas.fill_rrect(cr, 10.0, theme::FILL_1);
        canvas.draw_text(lbl, Rect::new(cr.x + 10.0, cr.y + 6.0, cr.w - 20.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
        let vs = if let Some(s) = sub { format!("{val} {s}") } else { val };
        canvas.draw_text(&vs, Rect::new(cr.x + 10.0, cr.y + 22.0, cr.w - 20.0, 16.0), theme::footnote(design).weight(600).tabular(), vc, Align::Left, VAlign::Middle);
        cx += cw + gap;
    }

    // Positions list
    let list_r = Rect::new(body.x - 4.0, st_y + 52.0, body.w + 8.0, (body.bottom() - st_y - 52.0).max(20.0));
    if data.positions.is_empty() {
        canvas.draw_text("No open positions", list_r, theme::caption(design), theme::LABEL_3, Align::Center, VAlign::Middle);
        return;
    }
    let row_h = 40.0;
    let max_scroll = (data.positions.len() as f32 * row_h - list_r.h).max(0.0);
    app.trading.scroll_y = app.trading.scroll_y.clamp(0.0, max_scroll);
    ui.scroll_area("trading-pos", list_r, max_scroll, false);

    ui.push_clip(list_r);
    canvas.with_clip(list_r, |c| {
        for (i, p) in data.positions.iter().enumerate() {
            let ry = list_r.y + i as f32 * row_h - app.trading.scroll_y;
            if ry + row_h < list_r.y || ry > list_r.bottom() { continue; }
            let rr = Rect::new(list_r.x + 4.0, ry, list_r.w - 8.0, row_h);
            if i + 1 < data.positions.len() {
                c.fill_rect(Rect::new(rr.x, rr.bottom() - 1.0, rr.w, 1.0), theme::SEPARATOR);
            }
            c.draw_text(&p.ticker, Rect::new(rr.x, rr.y + 5.0, 220.0, 16.0), theme::footnote(design).weight(600), theme::LABEL, Align::Left, VAlign::Middle);
            c.draw_text(&p.name, Rect::new(rr.x, rr.y + 21.0, 250.0, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);

            // Right pct pill (68px)
            let pill_r = Rect::new(rr.right() - 68.0, rr.cy() - 10.0, 68.0, 20.0);
            let p_col = tone(p.pnl);
            let p_bg = if p.pnl > 0.004 { theme::GREEN.with_alpha(0.18) } else if p.pnl < -0.004 { theme::RED.with_alpha(0.18) } else { theme::FILL_2 };
            c.fill_rrect(pill_r, 6.0, p_bg);
            let pnl_pct = if p.cost > 0.0 { p.pnl / p.cost * 100.0 } else { 0.0 };
            let pct_lbl = if presenting {
                "••••".to_string()
            } else {
                format::format_percent(pnl_pct, true)
            };
            c.draw_text(&pct_lbl, pill_r, theme::caption(design).weight(600).tabular(), p_col, Align::Center, VAlign::Middle);

            c.draw_text(&money(p.value, false), Rect::new(pill_r.x - 110.0, rr.y + 5.0, 100.0, 16.0), theme::footnote(design).tabular(), theme::LABEL, Align::Right, VAlign::Middle);
            c.draw_text(&money(p.pnl, true), Rect::new(pill_r.x - 110.0, rr.y + 21.0, 100.0, 14.0), theme::caption(design).tabular(), p_col, Align::Right, VAlign::Middle);

            if !presenting {
                let tip = format!("{} pcs · Ø {:.2} → {:.2} {}", format::format_number_en(p.quantity, 2), p.average_price, p.current_price, p.price_currency);
                ui.push_hit(crate::ui::HitZone {
                    id: format!("tr:p:{}", p.ticker),
                    rect: rr,
                    kind: crate::ui::HitKind::HoverId(p.ticker.clone()),
                    cursor: crate::ui::CursorKind::Default,
                    tooltip: Some(tip),
                    interactive: false,
                    layer: 1,
                });
            }
        }
    });
    ui.pop_clip();
}
