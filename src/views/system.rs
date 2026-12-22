use crate::app::App;
use crate::gfx::{Align, Canvas, IconId, IconWeight, Rect, VAlign};
use crate::state::format;
use crate::ui::theme;
use crate::ui::UiFrame;

const HISTORY: usize = 60;

pub fn draw_live(canvas: &mut Canvas<'_>, app: &App, box_rect: Rect) {
    let design = app.persisted.settings.design;
    let st = app.system.stats.as_ref();

    // Left: FPS + CPU
    let mut lx = box_rect.x + 12.0;
    let fps_val_r = Rect::new(lx, box_rect.y, 26.0, box_rect.h);
    match app.system.fps_error.as_deref() {
        Some("no-admin") => canvas.draw_icon(IconId::LockSimple, IconWeight::Bold, fps_val_r.right() - 6.0, box_rect.cy(), 11.0, theme::LABEL_3),
        Some("relogin") => canvas.draw_icon(IconId::SignOut, IconWeight::Bold, fps_val_r.right() - 6.0, box_rect.cy(), 11.0, theme::ORANGE),
        _ => {
            let s = app.system.fps.map(|f| format!("{}", f.round() as i32)).unwrap_or_else(|| "–".into());
            canvas.draw_text(&s, fps_val_r, theme::footnote(design).weight(600).tabular(), theme::LABEL, Align::Right, VAlign::Middle);
        }
    }
    lx += 30.0;
    canvas.draw_text("FPS", Rect::new(lx, box_rect.y, 28.0, box_rect.h), theme::caption(design).weight(500), theme::LABEL_3, Align::Left, VAlign::Middle);
    lx += 36.0;
    draw_mini_stat(canvas, lx, box_rect, "CPU", st.map(|s| s.cpu), design);

    // Right: GPU + RAM
    let ram_pct = st.and_then(|s| if s.mem_total > 0 { Some((s.mem_used as f32 / s.mem_total as f32) * 100.0) } else { None });
    draw_mini_stat(canvas, box_rect.right() - 12.0 - 62.0, box_rect, "RAM", ram_pct, design);
    draw_mini_stat(canvas, box_rect.right() - 12.0 - 134.0, box_rect, "GPU", st.and_then(|s| s.gpu.map(|v| v as f32)), design);
}

fn draw_mini_stat(canvas: &mut Canvas<'_>, x: f32, box_rect: Rect, label: &str, val: Option<f32>, design: crate::state::DesignMode) {
    canvas.draw_text(label, Rect::new(x, box_rect.y, 28.0, box_rect.h), theme::caption(design).weight(500), theme::LABEL_3, Align::Left, VAlign::Middle);
    let txt = val.map(|v| format!("{}%", v.round() as i32)).unwrap_or_else(|| "–".into());
    let col = theme::level_color(val.unwrap_or(0.0));
    canvas.draw_text(&txt, Rect::new(x + 28.0, box_rect.y, 34.0, box_rect.h), theme::footnote(design).weight(600).tabular(), col, Align::Right, VAlign::Middle);
}

pub fn draw(canvas: &mut Canvas<'_>, _ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let Some(s) = app.system.stats.clone() else { return };
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, 152.0);
    canvas.fill_rrect(body, 14.0, theme::FILL_1);

    let gb = |b: u64| format::format_number_en(b as f64 / 1_073_741_824.0, 1);
    let mem_pct = if s.mem_total > 0 { (s.mem_used as f32 / s.mem_total as f32) * 100.0 } else { 0.0 };
    let gpu_detail = {
        let mut parts = Vec::new();
        if let Some(n) = &s.gpu_name { if !n.is_empty() { parts.push(n.clone()); } }
        if s.gpu_mem_total > 0 { parts.push(format!("{} / {} GB", gb(s.gpu_mem_used), gb(s.gpu_mem_total))); }
        if parts.is_empty() { "Not available".into() } else { parts.join(" · ") }
    };
    let ping_lvl = match s.ping {
        None => 100.0,
        Some(p) if p >= 150 => 95.0,
        Some(p) if p >= 60 => 70.0,
        Some(_) => 0.0,
    };
    let ping_max = app.system.hist_ping.iter().copied().filter(|v| v.is_finite()).fold(60.0f32, f32::max);

    let rows: [(IconId, &str, String, &[f32], f32, String, f32); 4] = [
        (IconId::Cpu, "CPU", s.cpu_name, &app.system.hist_cpu, 100.0, format!("{} %", s.cpu.round() as i32), s.cpu),
        (IconId::Ram, "RAM", format!("{} / {} GB", gb(s.mem_used), gb(s.mem_total)), &app.system.hist_mem, 100.0, format!("{} %", mem_pct.round() as i32), mem_pct),
        (IconId::Gpu, "GPU", gpu_detail, &app.system.hist_gpu, 100.0, s.gpu.map(|g| format!("{} %", g.round() as i32)).unwrap_or_else(|| "–".into()), s.gpu.unwrap_or(0.0) as f32),
        (IconId::WifiHigh, "Ping", "1.1.1.1".into(), &app.system.hist_ping, ping_max, s.ping.map(|p| format!("{p} ms")).unwrap_or_else(|| "Offline".into()), ping_lvl),
    ];

    let row_h = 38.0;
    for (i, (ic, lbl, detail, hist, max_v, val_s, lvl)) in rows.iter().enumerate() {
        let rr = Rect::new(body.x, body.y + i as f32 * row_h, body.w, row_h);
        if i + 1 < 4 {
            canvas.fill_rect(Rect::new(rr.x + 12.0, rr.bottom() - 1.0, rr.w - 24.0, 1.0), theme::SEPARATOR);
        }
        canvas.draw_icon(*ic, IconWeight::Bold, rr.x + 19.5, rr.cy(), 15.0, theme::LABEL_3);
        canvas.draw_text(lbl, Rect::new(rr.x + 39.0, rr.y, 40.0, rr.h), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
        canvas.draw_text(detail, Rect::new(rr.x + 91.0, rr.y, 232.0, rr.h), theme::caption(design).tabular(), theme::LABEL_3, Align::Left, VAlign::Middle);

        let tr = Rect::new(rr.x + 333.0, rr.cy() - 11.0, (rr.right() - 80.0 - (rr.x + 333.0)).max(20.0), 22.0);
        let col = theme::level_color(*lvl);
        draw_sparkline(canvas, tr, hist, *max_v, col);

        canvas.draw_text(val_s, Rect::new(rr.right() - 70.0, rr.y, 58.0, rr.h), theme::footnote(design).weight(600).tabular(), col, Align::Right, VAlign::Middle);
    }
}

fn draw_sparkline(canvas: &Canvas<'_>, rect: Rect, values: &[f32], max_v: f32, color: crate::gfx::Color) {
    let base_y = rect.bottom() - 1.0;
    canvas.draw_line(rect.x, base_y, rect.right(), base_y, 1.0, theme::SEPARATOR);
    if values.len() < 2 { return; }
    let step = rect.w / (HISTORY - 1) as f32;
    let offset = HISTORY.saturating_sub(values.len());
    let mut seg: Vec<(f32, f32)> = Vec::new();
    for (i, &v) in values.iter().enumerate() {
        if !v.is_finite() {
            if seg.len() >= 2 {
                canvas.stroke_polyline(&seg, 1.5, color.mul_alpha(0.8));
            }
            seg.clear();
            continue;
        }
        let x = rect.x + (offset + i) as f32 * step;
        let norm = (v / max_v.max(1.0)).clamp(0.0, 1.0);
        let y = base_y - norm * (rect.h - 2.0);
        seg.push((x, y));
    }
    if seg.len() >= 2 {
        canvas.stroke_polyline(&seg, 1.5, color.mul_alpha(0.8));
    }
}
