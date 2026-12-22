use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::state::format;
use crate::ui::theme;
use crate::ui::{Action, CursorKind, HitKind, HitZone, SliderTarget, UiFrame};

pub const MIXER_ROW: f32 = 34.0;
pub const MIXER_MAX_ROWS: usize = 5;

pub fn draw_equalizer(canvas: &Canvas<'_>, x: f32, y: f32, height: f32, values: &[f32; 4], color: Color) {
    for (i, &v) in values.iter().enumerate() {
        let h = (height * v.clamp(0.18, 1.0)).max(2.0);
        let bx = x + i as f32 * 4.5; // 2.5px bar + 2px gap
        let by = y + (height - h) * 0.5;
        canvas.fill_rrect(Rect::new(bx, by, 2.5, h), 1.25, color);
    }
}

pub fn draw_live(canvas: &mut Canvas<'_>, app: &App, box_rect: Rect) {
    let Some(np) = &app.media.np else { return };
    let design = app.persisted.settings.design;
    let accent = Color::rgb_f(app.media.accent_rgb[0], app.media.accent_rgb[1], app.media.accent_rgb[2], 1.0);

    // Left: 20x20 rounded artwork or note icon
    let art_r = Rect::new(box_rect.x + 9.0, box_rect.cy() - 10.0, 20.0, 20.0);
    if let Some(src) = np.artwork.as_deref() {
        if canvas.draw_data_url_cover(src, art_r, 5.0, 1.0) {
        } else {
            canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 15.0, accent);
        }
    } else {
        canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 15.0, accent);
    }

    if app.persisted.settings.clock_while_music {
        // Center: title truncated, right: compact clock
        let clock_w = 48.0;
        let title_r = Rect::new(art_r.right() + 6.0, box_rect.y, (box_rect.right() - 9.0 - clock_w - (art_r.right() + 6.0) - 8.0).max(20.0), box_rect.h);
        canvas.draw_text(
            np.title.trim(),
            title_r,
            theme::caption(design).weight(500),
            theme::LABEL,
            Align::Left,
            VAlign::Middle,
        );
        crate::views::draw_clock_readout(
            canvas,
            Rect::new(box_rect.right() - 9.0 - clock_w, box_rect.y, clock_w, box_rect.h),
            app.persisted.settings.units.clock,
            design,
            Align::Right,
        );
    } else {
        // Center: marquee title • artist; right: equalizer
        let eq_x = box_rect.right() - 9.0 - 16.0;
        let marq_r = Rect::new(art_r.right() + 8.0, box_rect.y, (eq_x - 12.0 - (art_r.right() + 8.0)).max(20.0), box_rect.h);
        let text = match (np.title.trim(), np.artist.trim()) {
            ("", a) => a.to_string(),
            (t, "") => t.to_string(),
            (t, a) => format!("{t} • {a}"),
        };
        if !text.is_empty() {
            let st = theme::caption(design).weight(500).no_ellipsis();
            let (tw, _) = canvas.measure_text(&text, st, 2000.0);
            canvas.with_clip(marq_r, |c| {
                if tw <= marq_r.w + 0.5 {
                    c.draw_text(&text, marq_r, st, theme::LABEL, Align::Center, VAlign::Middle);
                } else {
                    let gap = 32.0;
                    let cycle = tw + gap;
                    let off = app.media.marquee_offset.rem_euclid(cycle);
                    c.draw_text(&text, Rect::new(marq_r.x - off, marq_r.y, tw + 4.0, marq_r.h), st, theme::LABEL, Align::Left, VAlign::Middle);
                    c.draw_text(&text, Rect::new(marq_r.x - off + cycle, marq_r.y, tw + 4.0, marq_r.h), st, theme::LABEL, Align::Left, VAlign::Middle);
                }
            });
        }
        draw_equalizer(canvas, eq_x, box_rect.cy() - 6.0, 12.0, &app.media.eq_values, accent);
    }
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let Some(np) = app.media.np.clone() else {
        canvas.draw_text(
            "Nothing playing",
            rect,
            theme::heading_body(design).weight(400),
            theme::LABEL_3,
            Align::Center,
            VAlign::Middle,
        );
        return;
    };

    let body = Rect::new(rect.x + 20.0, rect.y + 4.0, rect.w - 40.0, rect.h - 4.0);
    let accent = Color::rgb_f(app.media.accent_rgb[0], app.media.accent_rgb[1], app.media.accent_rgb[2], 1.0);

    // Top row: artwork (56x56) + title/artist + controls + equalizer
    let ctrl_w = 32.0 + 4.0 + 36.0 + 4.0 + 32.0;
    let eq_w = 16.0;
    let source_w = (body.w - ctrl_w - eq_w - 24.0).max(100.0);
    let src_r = Rect::new(body.x, body.y, source_w, 56.0);
    let src_hover = ui.is_hovered("np:source");
    let src_scale = ui.press_scale("np:source", false);
    if (src_scale - 1.0).abs() > 0.001 {
        canvas.push_scale_around(src_r.cx(), src_r.cy(), src_scale, src_scale);
    }

    let art_r = Rect::new(src_r.x, src_r.y, 56.0, 56.0);
    let art_scale = if np.is_playing { 1.0 } else { 0.90 };
    canvas.push_scale_around(art_r.cx(), art_r.cy(), art_scale, art_scale);
    if let Some(src) = np.artwork.as_deref() {
        if canvas.draw_data_url_cover(src, art_r, 12.0, 1.0) {
        } else {
            canvas.fill_rrect(art_r, 12.0, theme::FILL_2);
            canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 22.0, theme::LABEL_3);
        }
    } else {
        canvas.fill_rrect(art_r, 12.0, theme::FILL_2);
        canvas.draw_icon(IconId::MusicNoteSimple, IconWeight::Fill, art_r.cx(), art_r.cy(), 22.0, theme::LABEL_3);
    }
    if !np.is_playing {
        canvas.fill_rrect(art_r, 12.0, Color::rgba(0, 0, 0, 0.35));
    }
    if src_hover {
        canvas.fill_rrect(art_r, 12.0, Color::rgba(0, 0, 0, 0.45));
        canvas.draw_icon(IconId::ArrowUpRight, IconWeight::Bold, art_r.cx(), art_r.cy(), 20.0, theme::LABEL);
    }
    canvas.pop_transform();

    // Title & Artist
    let text_x = art_r.right() + 12.0;
    let text_w = (src_r.right() - text_x).max(20.0);
    let t_rect = Rect::new(text_x, src_r.y + 8.0, text_w, 20.0);
    let t_st = theme::title(design).weight(600).no_ellipsis();
    let (ttw, _) = canvas.measure_text(&np.title, t_st, 2000.0);
    canvas.with_clip(t_rect, |c| {
        if ttw <= t_rect.w + 0.5 {
            c.draw_text(&np.title, t_rect, t_st, theme::LABEL, Align::Left, VAlign::Middle);
        } else {
            let cycle = ttw + 32.0;
            let off = app.media.title_marquee_offset.rem_euclid(cycle);
            c.draw_text(&np.title, Rect::new(t_rect.x - off, t_rect.y, ttw + 4.0, t_rect.h), t_st, theme::LABEL, Align::Left, VAlign::Middle);
            c.draw_text(&np.title, Rect::new(t_rect.x - off + cycle, t_rect.y, ttw + 4.0, t_rect.h), t_st, theme::LABEL, Align::Left, VAlign::Middle);
        }
    });
    canvas.draw_text(
        &np.artist,
        Rect::new(text_x, src_r.y + 29.0, text_w, 18.0),
        theme::body(design),
        theme::LABEL_2,
        Align::Left,
        VAlign::Middle,
    );
    if (src_scale - 1.0).abs() > 0.001 {
        canvas.pop_transform();
    }
    let source_name = app.media.mixer_apps.iter().find(|a| a.media).map(|a| a.name.as_str());
    let tip = source_name.map(|n| format!("Open in {n}")).unwrap_or_else(|| "Open app".into());
    ui.click_tip("np:source", src_r, Action::MediaOpenSource, tip);

    // Controls: Prev (32), Play/Pause (36), Next (32)
    let cx = body.right() - eq_w - 12.0 - ctrl_w;
    let cy = body.y + 28.0;
    let prev_r = Rect::new(cx, cy - 16.0, 32.0, 32.0);
    let play_r = Rect::new(prev_r.right() + 4.0, cy - 18.0, 36.0, 36.0);
    let next_r = Rect::new(play_r.right() + 4.0, cy - 16.0, 32.0, 32.0);

    for (id, r, ic, sz, act, tip) in [
        ("np:prev", prev_r, IconId::SkipBack, 16.0, Action::MediaPrev, "Previous"),
        ("np:play", play_r, if np.is_playing { IconId::Pause } else { IconId::Play }, 20.0, Action::MediaToggle, if np.is_playing { "Pause" } else { "Play" }),
        ("np:next", next_r, IconId::SkipForward, 16.0, Action::MediaNext, "Next"),
    ] {
        let sc = ui.press_scale(id, false);
        if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(r.cx(), r.cy(), sc, sc); }
        if ui.is_pressed(id) {
            canvas.fill_circle(r.cx(), r.cy(), r.w * 0.5, theme::FILL_3);
        } else if ui.is_hovered(id) {
            canvas.fill_circle(r.cx(), r.cy(), r.w * 0.5, theme::FILL_2);
        }
        canvas.draw_icon(ic, IconWeight::Fill, r.cx(), r.cy(), sz, theme::LABEL);
        if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
        ui.click_tip(id, r, act, tip);
    }

    draw_equalizer(canvas, body.right() - 16.0, cy - 8.0, 16.0, &app.media.eq_values, accent);

    // Progress bar (mt-3.5 = 14)
    let prog_y = body.y + 70.0;
    let y;
    if np.duration > 0.0 {
        let live_pos = if app.media.scrubbing {
            app.media.scrub_ratio as f64 * np.duration
        } else {
            app.media.live_position()
        };
        let ratio = (live_pos / np.duration).clamp(0.0, 1.0) as f32;
        let lbl_col = if app.media.scrubbing { theme::LABEL } else { theme::LABEL_3 };
        let elapsed_s = format::format_mmss_floor(live_pos);
        let rem_s = format!("-{}", format::format_mmss_floor((np.duration - live_pos).max(0.0)));
        canvas.draw_text(&elapsed_s, Rect::new(body.x, prog_y, 36.0, 16.0), theme::caption(design).weight(500).tabular(), lbl_col, Align::Left, VAlign::Middle);
        canvas.draw_text(&rem_s, Rect::new(body.right() - 36.0, prog_y, 36.0, 16.0), theme::caption(design).weight(500).tabular(), lbl_col, Align::Right, VAlign::Middle);

        let hit_r = Rect::new(body.x + 46.0, prog_y, body.w - 92.0, 16.0);
        let active = app.media.scrubbing || (np.can_seek && ui.hovered_in_rect(hit_r));
        let bar_h = if active { 9.0 } else { 5.0 };
        let bar_r = Rect::new(hit_r.x, hit_r.cy() - bar_h * 0.5, hit_r.w, bar_h);
        canvas.fill_rrect(bar_r, bar_h * 0.5, theme::FILL_2);
        if ratio > 0.001 {
            canvas.fill_rrect(
                Rect::new(bar_r.x, bar_r.y, (bar_r.w * ratio).max(bar_h), bar_h),
                bar_h * 0.5,
                if active { theme::LABEL } else { theme::LABEL_2 },
            );
        }
        if np.can_seek {
            ui.push_hit(HitZone {
                id: "np:seek".into(),
                rect: hit_r,
                kind: HitKind::Slider {
                    id: "np:seek".into(),
                    rect: hit_r,
                    min: 0.0,
                    max: 1.0,
                    step: 0.001,
                    on_change: SliderTarget::MediaSeek,
                },
                cursor: CursorKind::Pointer,
                tooltip: None,
                interactive: true,
                layer: 1,
            });
        }
        y = prog_y + 24.0;
    } else {
        y = prog_y + 22.0;
    }

    // Bottom row: Lyrics / Mixer label + active lyric line + Mixer toggle
    let has_lyrics = app.persisted.settings.show_lyrics
        && app.media.lyrics.as_ref().is_some_and(|l| !l.is_empty());
    let left_lbl = if has_lyrics { "Lyrics" } else { "Mixer" };
    canvas.draw_text(
        left_lbl,
        Rect::new(body.x, y, 64.0, 28.0),
        theme::footnote(design),
        theme::LABEL_2,
        Align::Left,
        VAlign::Middle,
    );

    if has_lyrics {
        if let Some(lines) = &app.media.lyrics {
            let slot_r = Rect::new(body.x + 74.0, y + 1.0, (body.w - 148.0).max(20.0), 26.0);
            let cur = if app.media.lyric_active_idx >= 0 {
                lines.get(app.media.lyric_active_idx as usize)
            } else {
                None
            };
            let t = crate::gfx::motion::ease_out(app.media.lyric_roll_t.clamp(0.0, 1.0));
            canvas.with_clip(slot_r, |c| {
                if t < 0.99 && !app.media.lyric_prev_text.is_empty() {
                    c.push_opacity(1.0 - t);
                    c.draw_text(
                        &app.media.lyric_prev_text,
                        Rect::new(slot_r.x, slot_r.y - 26.0 * t, slot_r.w, slot_r.h),
                        theme::body(design),
                        theme::LABEL,
                        Align::Center,
                        VAlign::Middle,
                    );
                    c.pop_opacity();
                }
                if let Some(line) = cur {
                    if !line.text.is_empty() {
                        let st = if line.romanized { theme::body(design).italic() } else { theme::body(design) };
                        let (lw, _) = c.measure_text(&line.text, st.no_ellipsis(), 2000.0);
                        let y_off = 26.0 * (1.0 - t);
                        c.push_opacity(t);
                        if lw <= slot_r.w + 0.5 {
                            c.draw_text(&line.text, Rect::new(slot_r.x, slot_r.y + y_off, slot_r.w, slot_r.h), st, theme::LABEL, Align::Center, VAlign::Middle);
                        } else {
                            let overflow = (lw - slot_r.w + 8.0).ceil();
                            let elapsed = (app.media.lyric_line_started_at.elapsed().as_secs_f32() - 0.6).max(0.0);
                            let sx = (elapsed * 40.0).min(overflow);
                            c.draw_text(&line.text, Rect::new(slot_r.x - sx, slot_r.y + y_off, lw + 8.0, slot_r.h), st.no_ellipsis(), theme::LABEL, Align::Left, VAlign::Middle);
                        }
                        c.pop_opacity();
                    }
                }
            });
        }
    }

    // Mixer toggle chevron button (28x28)
    let tog_r = Rect::new(body.right() - 28.0, y, 28.0, 28.0);
    let tog_bg = if app.media.mixer_open {
        theme::FILL_2
    } else if ui.is_hovered("np:mixer") {
        theme::FILL_1
    } else {
        Color::TRANSPARENT
    };
    if tog_bg.a > 0.0 {
        canvas.fill_circle(tog_r.cx(), tog_r.cy(), 14.0, tog_bg);
    }
    let tog_fg = if app.media.mixer_open || ui.is_hovered("np:mixer") { theme::LABEL } else { theme::LABEL_3 };
    if app.media.mixer_open {
        canvas.push_rotate_around(tog_r.cx(), tog_r.cy(), 180.0);
    }
    canvas.draw_icon(IconId::CaretDown, IconWeight::Bold, tog_r.cx(), tog_r.cy(), 13.0, tog_fg);
    if app.media.mixer_open {
        canvas.pop_transform();
    }
    ui.click_tip("np:mixer", tog_r, Action::MediaToggleMixer, "Volume per app");

    // Expanded Mixer list
    if app.media.mixer_open {
        let div_y = y + 36.0;
        canvas.fill_rect(Rect::new(body.x + 2.0, div_y, body.w - 4.0, 1.0), theme::SEPARATOR);
        let mut ry = div_y + 7.0;

        enum MRow<'a> {
            System { level: f32, muted: bool },
            App(&'a crate::backend::mixer::AppVolume),
        }
        let mut rows: Vec<MRow<'_>> = Vec::new();
        for a in app.media.mixer_apps.iter().filter(|a| a.media) {
            rows.push(MRow::App(a));
        }
        if let Some(sv) = &app.media.system_vol {
            rows.push(MRow::System { level: sv.level, muted: sv.muted });
        }
        for a in app.media.mixer_apps.iter().filter(|a| !a.media) {
            rows.push(MRow::App(a));
        }

        for row in rows.iter().take(MIXER_MAX_ROWS) {
            let row_r = Rect::new(body.x, ry, body.w, MIXER_ROW);
            if row_r.bottom() > rect.bottom() + 2.0 {
                break;
            }
            let (id, name, icon_opt, level, muted, is_media) = match row {
                MRow::System { level, muted } => ("system".to_string(), "System".to_string(), None, *level, *muted, false),
                MRow::App(a) => (a.id.clone(), a.name.clone(), a.icon.as_deref(), a.level, a.muted, a.media),
            };
            let mute_r = Rect::new(row_r.x, row_r.cy() - 14.0, 28.0, 28.0);
            if let Some(ic_url) = icon_opt {
                if canvas.draw_data_url_cover(ic_url, Rect::new(mute_r.cx() - 9.0, mute_r.cy() - 9.0, 18.0, 18.0), 5.0, if muted { 0.4 } else { 1.0 }) {
                } else {
                    canvas.draw_icon(IconId::SpeakerHigh, IconWeight::Fill, mute_r.cx(), mute_r.cy(), 15.0, if muted { theme::RED } else { theme::LABEL_2 });
                }
                if muted {
                    canvas.fill_circle(mute_r.right() - 4.0, mute_r.bottom() - 4.0, 7.0, theme::NOTCH);
                    canvas.draw_icon(IconId::SpeakerSimpleSlash, IconWeight::Fill, mute_r.right() - 4.0, mute_r.bottom() - 4.0, 9.0, theme::RED);
                }
            } else {
                let ic = if muted || level <= 0.001 {
                    IconId::SpeakerSimpleSlash
                } else if level < 0.34 {
                    IconId::SpeakerNone
                } else if level < 0.67 {
                    IconId::SpeakerLow
                } else {
                    IconId::SpeakerHigh
                };
                canvas.draw_icon(ic, IconWeight::Fill, mute_r.cx(), mute_r.cy(), 15.0, if muted { theme::RED } else { theme::LABEL_2 });
            }
            ui.click_tip(format!("mx:m:{id}"), mute_r, Action::MixerToggleMute(id.clone()), if muted { "Unmute" } else { "Mute" });

            let name_col = if is_media { theme::LABEL } else { theme::LABEL_2 };
            canvas.draw_text(
                &name,
                Rect::new(mute_r.right() + 8.0, row_r.y, 128.0, row_r.h),
                theme::footnote(design).weight(if is_media { 500 } else { 400 }),
                name_col,
                Align::Left,
                VAlign::Middle,
            );

            let bar_hit = Rect::new(mute_r.right() + 144.0, row_r.cy() - 8.0, (row_r.right() - 40.0 - (mute_r.right() + 144.0)).max(40.0), 16.0);
            let bar_active = ui.hovered_in_rect(bar_hit) || ui.is_pressed(&format!("mx:s:{id}"));
            let bh = if bar_active { 9.0 } else { 5.0 };
            let br = Rect::new(bar_hit.x, bar_hit.cy() - bh * 0.5, bar_hit.w, bh);
            canvas.fill_rrect(br, bh * 0.5, theme::FILL_2);
            let shown = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
            if shown > 0.001 {
                canvas.fill_rrect(
                    Rect::new(br.x, br.y, (br.w * shown).max(bh), bh),
                    bh * 0.5,
                    if bar_active { theme::LABEL } else { theme::LABEL_2 },
                );
            }
            ui.push_hit(HitZone {
                id: format!("mx:s:{id}"),
                rect: bar_hit,
                kind: HitKind::Slider {
                    id: format!("mx:s:{id}"),
                    rect: bar_hit,
                    min: 0.0,
                    max: 1.0,
                    step: 0.01,
                    on_change: SliderTarget::MixerApp(id.clone()),
                },
                cursor: CursorKind::Pointer,
                tooltip: None,
                interactive: true,
                layer: 1,
            });

            canvas.draw_text(
                &format!("{}", (shown * 100.0).round() as i32),
                Rect::new(row_r.right() - 32.0, row_r.y, 32.0, row_r.h),
                theme::caption(design).weight(500).tabular(),
                theme::LABEL_3,
                Align::Right,
                VAlign::Middle,
            );
            ry += MIXER_ROW;
        }
        if app.media.mixer_apps.is_empty() {
            let empty_msg = if app.media.mixer_loading {
                "Loading…"
            } else if app.media.mixer_timed_out {
                "Audio mixer unavailable"
            } else {
                "No app is playing sound"
            };
            canvas.draw_text(
                empty_msg,
                Rect::new(body.x, ry, body.w, 24.0),
                theme::caption(design),
                theme::LABEL_3,
                Align::Center,
                VAlign::Middle,
            );
        }
    }
}
