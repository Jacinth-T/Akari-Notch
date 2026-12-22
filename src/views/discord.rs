use crate::app::App;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, UiFrame};
use crate::views::now_playing::draw_equalizer;

fn draw_guild_icon(canvas: &mut Canvas<'_>, call: &crate::backend::discord::Call, rect: Rect, design: crate::state::DesignMode) {
    let r = rect.w * 0.3;
    if let Some(url) = call.guild_icon.as_deref() {
        if canvas.draw_data_url_cover(url, rect, r, 1.0) {
            return;
        }
    }
    canvas.fill_rrect(rect, r, theme::FILL_3);
    let label = call.guild_name.as_deref().unwrap_or(&call.channel_name);
    let initials: String = label
        .split_whitespace()
        .take(3)
        .filter_map(|w| w.chars().next())
        .collect::<String>()
        .to_uppercase();
    let st = if rect.w >= 32.0 {
        theme::body(design).weight(600)
    } else {
        theme::caption(design).size(9.0).weight(600)
    };
    canvas.draw_text(&initials, rect, st, theme::LABEL, Align::Center, VAlign::Middle);
}

pub fn draw_live(canvas: &mut Canvas<'_>, app: &App, box_rect: Rect) {
    let Some(call) = &app.snapshots.discord.call else { return };
    let design = app.persisted.settings.design;
    draw_guild_icon(canvas, call, Rect::new(box_rect.x + 9.0, box_rect.cy() - 10.0, 20.0, 20.0), design);
    if call.deaf {
        canvas.draw_icon(IconId::SpeakerSimpleSlash, IconWeight::Fill, box_rect.right() - 18.5, box_rect.cy(), 15.0, theme::RED);
    } else if call.mute {
        canvas.draw_icon(IconId::MicrophoneSlash, IconWeight::Fill, box_rect.right() - 18.5, box_rect.cy(), 15.0, theme::RED);
    } else {
        draw_equalizer(canvas, box_rect.right() - 27.0, box_rect.cy() - 6.0, 12.0, &app.media.eq_values, theme::GREEN);
    }
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    let snap = app.snapshots.discord.clone();
    let Some(call) = snap.call else {
        let ready = snap.status == "ready";
        let title = if ready {
            "No call"
        } else {
            match snap.status.as_str() {
                "off" => "Discord is off",
                "no-config" => "Client ID and secret missing",
                "no-client" => "Discord isn't running",
                "connecting" => "Connecting to Discord …",
                "authorizing" => "Confirm in Discord",
                _ => "Connection failed",
            }
        };
        let text = if ready {
            Some("As soon as you join a voice channel, it shows up here.".to_string())
        } else if snap.status == "authorizing" {
            Some("Discord asks once whether the notch may see your voice status.".to_string())
        } else {
            snap.error.clone()
        };
        let act = if snap.status == "no-config" {
            Some(("Set up", None, false, Action::OpenSettingsSection("discord".into())))
        } else {
            None
        };
        widgets::draw_empty(canvas, ui, rect, IconId::DiscordLogo, title, text.as_deref(), act, design);
        return;
    };

    let body = Rect::new(rect.x + 20.0, rect.y + 4.0, rect.w - 40.0, rect.h - 16.0);
    // Header: guild icon 44x44 + channel name + guild name
    draw_guild_icon(canvas, &call, Rect::new(body.x, body.y, 44.0, 44.0), design);
    canvas.draw_text(&call.channel_name, Rect::new(body.x + 56.0, body.y + 4.0, body.w - 56.0, 20.0), theme::title(design).weight(600), theme::LABEL, Align::Left, VAlign::Middle);
    let guild = call.guild_name.as_deref().filter(|s| !s.is_empty()).unwrap_or("Private call");
    canvas.draw_text(guild, Rect::new(body.x + 56.0, body.y + 24.0, body.w - 56.0, 16.0), theme::footnote(design), theme::LABEL_2, Align::Left, VAlign::Middle);

    // Bottom: member avatars (max 6) + Mute / Deafen / Hang up (44x44 circles)
    let bot_y = body.bottom() - 44.0;
    let shown = call.members.len().min(6);
    for (i, m) in call.members.iter().take(6).enumerate() {
        let ax = body.x + i as f32 * 26.0;
        let ay = bot_y + 12.0;
        let ar = Rect::new(ax, ay, 32.0, 32.0);
        if m.speaking {
            canvas.fill_circle(ar.cx(), ar.cy(), 19.0, theme::GREEN);
        }
        canvas.fill_circle(ar.cx(), ar.cy(), 17.5, theme::NOTCH);
        if canvas.draw_data_url_cover(&m.avatar, ar, 16.0, if m.muted { 0.5 } else { 1.0 }) {
        } else {
            canvas.fill_circle(ar.cx(), ar.cy(), 16.0, theme::FILL_2);
            let ch = m.name.chars().next().unwrap_or('?').to_uppercase().to_string();
            canvas.draw_text(&ch, ar, theme::footnote(design).weight(600), if m.muted { theme::LABEL_3 } else { theme::LABEL_2 }, Align::Center, VAlign::Middle);
        }
        if m.muted {
            canvas.fill_circle(ar.right() - 5.0, ar.bottom() - 5.0, 7.0, theme::NOTCH);
            canvas.draw_icon(IconId::MicrophoneSlash, IconWeight::Fill, ar.right() - 5.0, ar.bottom() - 5.0, 9.0, theme::RED);
        }
    }
    if call.members.len() > shown {
        let tx = body.x + shown as f32 * 26.0 + 10.0;
        canvas.draw_text(&format!("+{}", call.members.len() - shown), Rect::new(tx, bot_y + 12.0, 32.0, 32.0), theme::caption(design).weight(500), theme::LABEL_3, Align::Left, VAlign::Middle);
    }

    // Buttons
    let btns: [(&str, IconId, Color, Color, &str, &str); 3] = [
        ("dc:mute", if call.mute { IconId::MicrophoneSlash } else { IconId::Microphone }, if call.mute { theme::LABEL } else { theme::FILL_2 }, if call.mute { theme::NOTCH } else { theme::LABEL }, if call.mute { "Unmute" } else { "Mute" }, "mute"),
        ("dc:deaf", if call.deaf { IconId::SpeakerSimpleSlash } else { IconId::Headphones }, if call.deaf { theme::LABEL } else { theme::FILL_2 }, if call.deaf { theme::NOTCH } else { theme::LABEL }, if call.deaf { "Undeafen" } else { "Deafen" }, "deafen"),
        ("dc:leave", IconId::PhoneDisconnect, theme::RED, theme::LABEL, "Hang up", "leave"),
    ];
    let mut bx = body.right() - 3.0 * 44.0 - 2.0 * 10.0;
    for (id, ic, bg, fg, tip, act) in btns {
        let br = Rect::new(bx, bot_y, 44.0, 44.0);
        let sc = ui.press_scale(id, false);
        if (sc - 1.0).abs() > 0.001 { canvas.push_scale_around(br.cx(), br.cy(), sc, sc); }
        canvas.fill_circle(br.cx(), br.cy(), 22.0, bg);
        canvas.draw_icon(ic, IconWeight::Fill, br.cx(), br.cy(), 20.0, fg);
        if (sc - 1.0).abs() > 0.001 { canvas.pop_transform(); }
        ui.click_tip(id, br, Action::DiscordAction(act.into()), tip);
        bx += 54.0;
    }
}
