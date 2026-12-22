use std::time::Instant;

use crate::app::App;
use crate::app_types::VaultScreen;
use crate::gfx::{Align, Canvas, Color, IconId, IconWeight, Rect, VAlign};
use crate::ui::theme;
use crate::ui::widgets;
use crate::ui::{Action, SliderTarget, UiFrame};

#[cfg(test)]
mod batch3_vault_tests {
    use super::vault_error_text;

    #[test]
    fn vault_errors_map_lockout_and_wrong_codes() {
        assert!(vault_error_text("wrong:3").contains("3"));
        assert!(!vault_error_text("wrong:3").starts_with("wrong:"));
        assert!(vault_error_text("lockout:30").contains("30"));
        assert!(!vault_error_text("lockout:30").starts_with("lockout:"));
    }
}

pub fn vault_error_text(code: &str) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    if let Some(n) = code.strip_prefix("wrong:") {
        return Cow::Owned(format!("Wrong PIN – {n} left"));
    }
    if let Some(s) = code.strip_prefix("lockout:").or_else(|| code.strip_prefix("locked:")) {
        return Cow::Owned(format!("Too many tries – wait {s} s"));
    }
    match code {
        "missing" => Cow::Borrowed("Name and password are missing"),
        "secret" => Cow::Borrowed("Invalid key"),
        "not-otp" => Cow::Borrowed("Not a 2FA QR code"),
        "no-image" => Cow::Borrowed("No image in the clipboard"),
        "no-qr" => Cow::Borrowed("No QR code found"),
        "no-scan" => Cow::Borrowed("Paste a QR code or enter the key first"),
        "clipboard" => Cow::Borrowed("Clipboard busy, try again"),
        "hello-cancel" => Cow::Borrowed("Cancelled"),
        "hello-failed" => Cow::Borrowed("Windows Hello didn't work"),
        "hello-missing" => Cow::Borrowed("Windows Hello key is missing"),
        "unreadable" => Cow::Borrowed("Vault can't be read"),
        other => Cow::Owned(other.to_string()),
    }
}

pub fn generate_password(length: usize, digits: bool, symbols: bool) -> String {
    const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIGITS: &[u8] = b"23456789";
    const SYMBOLS: &[u8] = b"!#$%&*+-=?@_";

    let mut sets: Vec<&[u8]> = vec![LOWER, UPPER];
    if digits { sets.push(DIGITS); }
    if symbols { sets.push(SYMBOLS); }
    let mut pool = Vec::new();
    for s in &sets { pool.extend_from_slice(s); }

    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15);
    let mut next_u64 = || -> u64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    // Mix in CSPRNG bytes from Windows BCryptGenRandom
    #[cfg(windows)]
    let mut rnd = vec![0u8; length * 4 + 32];
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        let _ = BCryptGenRandom(None, &mut rnd, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    }
    let mut ri = 0usize;
    let mut rand_idx = |n: usize| -> usize {
        #[cfg(windows)]
        {
            if ri + 4 <= rnd.len() {
                let v = u32::from_le_bytes([rnd[ri], rnd[ri + 1], rnd[ri + 2], rnd[ri + 3]]);
                ri += 4;
                return (v as usize) % n;
            }
        }
        (next_u64() as usize) % n
    };

    let mut chars = Vec::with_capacity(length.max(sets.len()));
    for s in &sets {
        chars.push(s[rand_idx(s.len())] as char);
    }
    while chars.len() < length {
        chars.push(pool[rand_idx(pool.len())] as char);
    }
    // Fisher-Yates shuffle
    for i in (1..chars.len()).rev() {
        let j = rand_idx(i + 1);
        chars.swap(i, j);
    }
    chars.into_iter().collect()
}

pub fn strength_bits(pw: &str) -> u32 {
    if pw.is_empty() { return 0; }
    let mut pool = 0u32;
    if pw.chars().any(|c| c.is_ascii_lowercase()) { pool += 26; }
    if pw.chars().any(|c| c.is_ascii_uppercase()) { pool += 26; }
    if pw.chars().any(|c| c.is_ascii_digit()) { pool += 10; }
    if pw.chars().any(|c| !c.is_ascii_alphanumeric()) { pool += 20; }
    if pool == 0 { return 0; }
    (pw.chars().count() as f64 * (pool as f64).log2()).round() as u32
}

pub fn draw(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect) {
    let design = app.persisted.settings.design;
    if app.is_presenting() {
        widgets::draw_empty(
            canvas, ui, rect, IconId::EyeSlash,
            "Hidden in presentation mode",
            Some("The vault stays locked until presentation mode ends."),
            Some(("End presentation mode", None, false, Action::TogglePresentation)),
            design,
        );
        return;
    }

    let Some(st) = app.vault.status.clone() else {
        let t = app.ui.anim_time;
        let b = Rect::new(rect.x + 16.0, rect.y + 8.0, rect.w - 32.0, rect.h - 16.0);
        widgets::draw_skeleton(canvas, Rect::new(b.x, b.y, b.w, 28.0), t);
        widgets::draw_skeleton(canvas, Rect::new(b.x, b.y + 38.0, b.w, 40.0), t);
        widgets::draw_skeleton(canvas, Rect::new(b.x, b.y + 86.0, b.w, 40.0), t);
        return;
    };

    if st.unreadable {
        let confirming = app.vault.confirm_reset_sticky;
        widgets::draw_empty(
            canvas, ui, rect, IconId::WarningCircle,
            "Vault can't be read",
            Some("The file is damaged or from a different Windows account. Resetting deletes every entry."),
            Some((if confirming { "Really delete everything?" } else { "Reset vault" }, None, !confirming, Action::VaultReset)),
            design,
        );
        return;
    }

    if !st.has_pin || matches!(app.vault.screen, VaultScreen::Setup1 | VaultScreen::Setup2) {
        let title = if app.vault.screen == VaultScreen::Setup2 { "Confirm PIN" } else { "Set up the vault" };
        draw_pin_screen(canvas, ui, app, rect, title, true, false, false, design);
        return;
    }

    match app.vault.screen {
        VaultScreen::Hello => {
            draw_hello_screen(canvas, ui, app, rect, false, design);
            return;
        }
        VaultScreen::Pin => {
            draw_pin_screen(canvas, ui, app, rect, "Enter PIN", false, true, false, design);
            return;
        }
        VaultScreen::PasswordForm => {
            draw_password_form(canvas, ui, app, rect, design);
            return;
        }
        VaultScreen::TotpForm => {
            draw_totp_form(canvas, ui, app, rect, design);
            return;
        }
        VaultScreen::List | VaultScreen::Setup1 | VaultScreen::Setup2 => {}
    }

    // List screen
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 8.0);
    let totp_count = st.items.iter().filter(|i| i.kind == crate::backend::vault::Kind::Totp).count();
    let totp_lbl = if totp_count > 0 { format!("2FA {totp_count}") } else { "2FA".into() };
    let seg_opts = [
        ("Passwords", Action::VaultKind(false)),
        (totp_lbl.as_str(), Action::VaultKind(true)),
    ];
    let sw = widgets::measure_segmented(canvas, &["Passwords", totp_lbl.as_str()], false, design);
    widgets::draw_segmented(canvas, ui, "vault-kind", body.x, body.y, &seg_opts, if app.vault.totp_tab { 1 } else { 0 }, false, design);

    // Search field
    let search_r = Rect::new(body.x + sw + 8.0, body.y, (body.w - sw - 8.0).max(80.0), 28.0);
    canvas.fill_rrect(search_r, theme::RADIUS_SM, if ui.focused_input.as_deref() == Some("vault:q") { theme::FILL_2 } else { theme::FILL_1 });
    canvas.draw_icon(IconId::MagnifyingGlass, IconWeight::Bold, search_r.x + 14.0, search_r.cy(), 12.0, theme::LABEL_3);
    let in_r = Rect::new(search_r.x + 26.0, search_r.y, search_r.w - 32.0, search_r.h);
    let q_txt = app.vault.search.text.clone();
    let f_st = theme::footnote(design).no_ellipsis();
    canvas.with_clip(in_r, |c| {
        if q_txt.is_empty() {
            c.draw_text("Search", in_r, f_st, theme::LABEL_4, Align::Left, VAlign::Middle);
        } else {
            c.draw_text(&q_txt, in_r, f_st, theme::LABEL, Align::Left, VAlign::Middle);
        }
        if ui.focused_input.as_deref() == Some("vault:q") && ui.caret_blink_on {
            let (cx, _, _) = c.caret_pos(&q_txt, f_st, 1000.0, app.vault.search.utf16_pos(app.vault.search.cursor));
            c.fill_rect(Rect::new(in_r.x + cx, in_r.y + 7.0, 1.5, 14.0), theme::LABEL);
        }
    });
    ui.input_hit("vault:q", search_r, 1);

    let list_r = Rect::new(body.x - 4.0, body.y + 34.0, body.w + 8.0, (body.bottom() - body.y - 34.0).max(20.0));
    let q = q_txt.trim().to_lowercase();
    let mut items: Vec<_> = st.items.iter().filter(|it| {
        it.kind == (if app.vault.totp_tab { crate::backend::vault::Kind::Totp } else { crate::backend::vault::Kind::Password }) && (q.is_empty() || it.name.to_lowercase().contains(&q) || it.username.to_lowercase().contains(&q))
    }).cloned().collect();
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    if items.is_empty() {
        if !q.is_empty() {
            canvas.draw_text("Nothing found", list_r, theme::heading_body(design).weight(400), theme::LABEL_3, Align::Center, VAlign::Middle);
        } else if app.vault.totp_tab {
            widgets::draw_empty(canvas, ui, list_r, IconId::QrCode, "No 2FA codes yet", Some("Paste a QR code with Ctrl+V or type the key."), Some(("Add", Some(IconId::Plus), true, Action::VaultOpenAdd)), design);
        } else {
            widgets::draw_empty(canvas, ui, list_r, IconId::Key, "No passwords yet", Some("Logins stay encrypted on this PC."), Some(("Add", Some(IconId::Plus), true, Action::VaultOpenAdd)), design);
        }
    } else {
        let row_h = 44.0;
        let max_scroll = (items.len() as f32 * row_h - list_r.h).max(0.0);
        app.vault.scroll_y = app.vault.scroll_y.clamp(0.0, max_scroll);
        ui.scroll_area("vault-list", list_r, max_scroll, false);

        let now = Instant::now();
        let feedback = app.vault.feedback.as_ref().filter(|(_, _, u)| *u > now).map(|(id, t, _)| (id.clone(), t.clone()));

        ui.push_clip(list_r);
        canvas.with_clip(list_r, |c| {
            for (i, item) in items.iter().enumerate() {
                let ry = list_r.y + i as f32 * row_h - app.vault.scroll_y;
                if ry + row_h < list_r.y || ry > list_r.bottom() { continue; }
                let rr = Rect::new(list_r.x, ry, list_r.w, row_h);
                let hovered = ui.hovered_in_rect(rr);
                if hovered {
                    c.fill_rrect(rr, 10.0, theme::FILL_1);
                }

                // Monogram square (28x28)
                let mono = Rect::new(rr.x + 8.0, rr.cy() - 14.0, 28.0, 28.0);
                c.fill_rrect(mono, 8.0, theme::FILL_2);
                let ch = item.name.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
                c.draw_text(&ch, mono, theme::footnote(design).weight(600), theme::LABEL_2, Align::Center, VAlign::Middle);

                let is_fb = feedback.as_ref().is_some_and(|(id, _)| id == &item.id);
                let rev = app.vault.revealed.get(&item.id).filter(|(_, u)| *u > now).map(|(v, _)| v.clone());

                if item.kind == crate::backend::vault::Kind::Password {
                    let sub_w = (rr.w - 178.0).max(40.0);
                    c.draw_text(&item.name, Rect::new(mono.right() + 10.0, rr.y + 6.0, sub_w, 16.0), theme::body(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
                    if let Some((_, msg)) = is_fb.then_some(feedback.as_ref()).flatten() {
                        c.draw_icon(IconId::Check, IconWeight::Bold, mono.right() + 15.0, rr.y + 30.0, 11.0, theme::GREEN);
                        c.draw_text(msg, Rect::new(mono.right() + 24.0, rr.y + 23.0, (sub_w - 14.0).max(20.0), 14.0), theme::caption(design), theme::GREEN, Align::Left, VAlign::Middle);
                    } else if let Some(pw) = rev.as_deref() {
                        c.draw_text(pw, Rect::new(mono.right() + 10.0, rr.y + 23.0, sub_w, 14.0), theme::caption(design).tabular(), theme::LABEL, Align::Left, VAlign::Middle);
                    } else {
                        let un = if item.username.is_empty() { "No username" } else { item.username.as_str() };
                        c.draw_text(un, Rect::new(mono.right() + 10.0, rr.y + 23.0, sub_w, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
                    }

                    // Always-visible copy password button
                    let cp_r = Rect::new(rr.right() - 36.0, rr.cy() - 14.0, 28.0, 28.0);
                    widgets::draw_header_button(c, ui, &format!("va:cp:{}", item.id), cp_r, IconId::Key, IconWeight::Bold, false, false, None, "Copy password", Action::VaultCopy(item.id.clone(), "password".into()));
                    if hovered {
                        let ed_r = Rect::new(cp_r.x - 30.0, rr.cy() - 14.0, 28.0, 28.0);
                        widgets::draw_header_button(c, ui, &format!("va:ed:{}", item.id), ed_r, IconId::PencilSimple, IconWeight::Bold, false, false, None, "Edit", Action::VaultEdit(item.id.clone()));
                        let rv_r = Rect::new(ed_r.x - 30.0, rr.cy() - 14.0, 28.0, 28.0);
                        widgets::draw_header_button(c, ui, &format!("va:rv:{}", item.id), rv_r, if rev.is_some() { IconId::EyeSlash } else { IconId::Eye }, IconWeight::Bold, rev.is_some(), false, None, if rev.is_some() { "Hide" } else { "Show" }, Action::VaultReveal(item.id.clone()));
                        if !item.username.is_empty() {
                            let us_r = Rect::new(rv_r.x - 30.0, rr.cy() - 14.0, 28.0, 28.0);
                            widgets::draw_header_button(c, ui, &format!("va:us:{}", item.id), us_r, IconId::User, IconWeight::Bold, false, false, None, "Copy username", Action::VaultCopy(item.id.clone(), "username".into()));
                        }
                    }
                } else {
                    // TOTP row
                    let sub_w = (rr.w - 180.0).max(40.0);
                    c.draw_text(&item.name, Rect::new(mono.right() + 10.0, rr.y + 6.0, sub_w, 16.0), theme::body(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
                    if is_fb {
                        let msg = &feedback.as_ref().unwrap().1;
                        c.draw_icon(IconId::Check, IconWeight::Bold, mono.right() + 15.0, rr.y + 30.0, 11.0, theme::GREEN);
                        c.draw_text(msg, Rect::new(mono.right() + 24.0, rr.y + 23.0, sub_w, 14.0), theme::caption(design), theme::GREEN, Align::Left, VAlign::Middle);
                    } else if !item.username.is_empty() {
                        c.draw_text(&item.username, Rect::new(mono.right() + 10.0, rr.y + 23.0, sub_w, 14.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
                    }

                    let code_obj = app.vault.codes.get(&item.id);
                    let code_s = match code_obj {
                        Some(co) => {
                            let mid = (co.code.len() + 1) / 2;
                            format!("{} {}", &co.code[..mid], &co.code[mid..])
                        }
                        None => "••• •••".into(),
                    };
                    let ring_cx = rr.right() - 18.0;
                    if let Some(co) = code_obj {
                        let frac = (co.remaining as f32 / co.period.max(1) as f32).clamp(0.0, 1.0);
                        c.stroke_circle(ring_cx, rr.cy(), 7.0, 2.0, theme::FILL_2);
                        let col = if co.remaining <= 5 { theme::RED } else { theme::LABEL_2 };
                        c.draw_arc(ring_cx, rr.cy(), 7.0, -90.0, 360.0 * frac, 2.0, col);
                    } else {
                        c.stroke_circle(ring_cx, rr.cy(), 7.0, 2.0, theme::FILL_2);
                        c.draw_icon(IconId::LockSimple, IconWeight::Bold, ring_cx, rr.cy(), 9.0, theme::LABEL_4);
                    }
                    c.draw_text(&code_s, Rect::new(rr.right() - 120.0, rr.y, 82.0, rr.h), theme::title(design).weight(500).tracking(0.06).tabular(), theme::LABEL, Align::Right, VAlign::Middle);

                    ui.click(format!("va:tc:{}", item.id), Rect::new(rr.x, rr.y, rr.w - 30.0, rr.h), Action::VaultCopy(item.id.clone(), "code".into()));
                    if hovered {
                        let del_conf = app.vault.confirm_delete_id.as_ref().is_some_and(|(id, u)| id == &item.id && *u > now);
                        let dr = Rect::new(rr.right() - 150.0, rr.cy() - 14.0, 28.0, 28.0);
                        widgets::draw_header_button(c, ui, &format!("va:del:{}", item.id), dr, IconId::Trash, IconWeight::Bold, del_conf, false, del_conf.then_some(theme::RED), if del_conf { "Really delete?" } else { "Delete" }, Action::VaultDelete(item.id.clone()));
                    }
                }
            }
        });
        ui.pop_clip();
    }

    // Floating notice toast
    if let Some((msg, until)) = &app.vault.notice {
        if *until > Instant::now() {
            let st = theme::caption(design);
            let tw = canvas.measure_text(msg, st, 400.0).0;
            let tr = Rect::new(rect.cx() - (tw + 40.0) * 0.5, rect.bottom() - 32.0, tw + 40.0, 24.0);
            canvas.draw_rrect_shadow(tr, 12.0, 6.0, 10.0, Color::rgba(0, 0, 0, 0.45));
            canvas.fill_rrect(tr, 12.0, theme::ELEVATED);
            canvas.draw_icon(IconId::WarningCircle, IconWeight::Bold, tr.x + 14.0, tr.cy(), 12.0, theme::ORANGE);
            canvas.draw_text(msg, Rect::new(tr.x + 26.0, tr.y, tw + 6.0, tr.h), st, theme::LABEL_2, Align::Left, VAlign::Middle);
        }
    }
}

pub fn draw_hello_screen(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &App, rect: Rect, compact: bool, design: crate::state::DesignMode) {
    let mut y = if compact { rect.y + 8.0 } else { rect.cy() - 62.0 };
    if !compact {
        let pulse = if app.vault.hello_waiting { 0.65 + 0.35 * (app.ui.anim_time * 3.0).sin() } else { 1.0 };
        canvas.push_opacity(pulse);
        canvas.fill_circle(rect.cx(), y + 20.0, 20.0, theme::FILL_2);
        canvas.draw_icon(IconId::Fingerprint, IconWeight::Bold, rect.cx(), y + 20.0, 20.0, if app.vault.hello_waiting { theme::LABEL } else { theme::LABEL_2 });
        canvas.pop_opacity();
        y += 50.0;
    }
    canvas.draw_text("Unlock with Windows Hello", Rect::new(rect.x, y, rect.w, 18.0), theme::heading_body(design).weight(500), theme::LABEL, Align::Center, VAlign::Middle);
    y += 22.0;
    let sub = app.vault.hello_error.as_deref().unwrap_or("Confirm with face, finger or Windows PIN");
    let sub_c = if app.vault.hello_error.is_some() { theme::RED } else { theme::LABEL_3 };
    canvas.draw_text(sub, Rect::new(rect.x, y, rect.w, 16.0), theme::caption(design), sub_c, Align::Center, VAlign::Middle);
    y += 28.0;
    if app.vault.hello_waiting {
        let bw = widgets::measure_button(canvas, "Cancel", false, design);
        widgets::draw_button(canvas, ui, "va:hc", Rect::new(rect.cx() - bw * 0.5, y, bw, 28.0), "Cancel", None, false, false, design, Action::VaultCancelFlow);
    } else {
        let cw = widgets::measure_button(canvas, "Cancel", false, design);
        let tw = widgets::measure_button(canvas, "Try again", false, design);
        let sx = rect.cx() - (cw + 8.0 + tw) * 0.5;
        widgets::draw_button(canvas, ui, "va:hc", Rect::new(sx, y, cw, 28.0), "Cancel", None, false, false, design, Action::VaultCancelFlow);
        widgets::draw_button(canvas, ui, "va:hr", Rect::new(sx + cw + 8.0, y, tw, 28.0), "Try again", None, true, false, design, Action::VaultHelloRetry);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_pin_screen(
    canvas: &mut Canvas<'_>,
    ui: &mut UiFrame,
    app: &App,
    rect: Rect,
    title: &str,
    setup: bool,
    cancellable: bool,
    compact: bool,
    design: crate::state::DesignMode,
) {
    let shake_x = app.pin_shake_offset;
    let mut y = if compact { rect.y + 8.0 } else { rect.cy() - 68.0 };
    if !compact {
        canvas.fill_circle(rect.cx(), y + 20.0, 20.0, theme::FILL_2);
        canvas.draw_icon(if setup { IconId::ShieldCheck } else { IconId::LockSimple }, IconWeight::Bold, rect.cx(), y + 20.0, 18.0, theme::LABEL_2);
        y += 50.0;
    }
    canvas.draw_text(title, Rect::new(rect.x, y, rect.w, 18.0), theme::heading_body(design).weight(500), theme::LABEL, Align::Center, VAlign::Middle);
    y += 26.0;

    // 4 PIN dots
    let filled = app.vault.pin_input.char_len();
    let has_err = app.vault.pin_error.is_some();
    let dots_w = 4.0 * 12.0 + 3.0 * 14.0;
    let mut dx = rect.cx() - dots_w * 0.5 + shake_x;
    for i in 0..4 {
        let is_on = i < filled;
        let ring = if has_err && !is_on { theme::RED.with_alpha(0.7) } else { theme::LABEL_3 };
        canvas.stroke_circle(dx + 6.0, y + 6.0, 5.25, 1.5, ring);
        if is_on {
            canvas.fill_circle(dx + 6.0, y + 6.0, 6.0, theme::LABEL);
        }
        dx += 26.0;
    }
    y += 26.0;

    let (helper, h_col) = if app.vault.pin_wait_secs > 0 {
        let m = app.vault.pin_wait_secs / 60;
        let s = app.vault.pin_wait_secs % 60;
        (format!("Too many tries · again in {m}:{s:02}"), theme::ORANGE)
    } else if let Some(err) = &app.vault.pin_error {
        (err.clone(), theme::RED)
    } else {
        ("Type the digits".into(), theme::LABEL_4)
    };
    canvas.draw_text(&helper, Rect::new(rect.x, y, rect.w, 16.0), theme::caption(design).tabular(), h_col, Align::Center, VAlign::Middle);
    if cancellable {
        let cr = Rect::new(rect.cx() - 36.0, y + 20.0, 72.0, 20.0);
        canvas.draw_text("Cancel", cr, theme::caption(design), if ui.is_hovered("va:pc") { theme::LABEL_2 } else { theme::LABEL_3 }, Align::Center, VAlign::Middle);
        ui.click("va:pc", cr, Action::VaultCancelFlow);
    }
    ui.input_hit("vault:pin", rect, 0);
}

fn draw_password_form(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect, design: crate::state::DesignMode) {
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 12.0);
    let card = Rect::new(body.x, body.y, body.w, 144.0);
    widgets::draw_group_card(canvas, card);

    let r1 = Rect::new(card.x, card.y, card.w, 36.0);
    let r2 = Rect::new(card.x, card.y + 36.0, card.w, 36.0);
    let r3 = Rect::new(card.x, card.y + 72.0, card.w, 36.0);
    let r4 = Rect::new(card.x, card.y + 108.0, card.w, 36.0);
    canvas.fill_rect(Rect::new(card.x, r1.bottom() - 1.0, card.w, 1.0), theme::SEPARATOR);
    canvas.fill_rect(Rect::new(card.x, r2.bottom() - 1.0, card.w, 1.0), theme::SEPARATOR);
    canvas.fill_rect(Rect::new(card.x, r3.bottom() - 1.0, card.w, 1.0), theme::SEPARATOR);

    widgets::draw_row_labels(canvas, r1, 312.0, "Name", None, design);
    widgets::draw_text_field(canvas, ui, "vp:name", Rect::new(r1.right() - 312.0, r1.y + 4.0, 300.0, 28.0), &mut app.vault.pw_name, "e.g. GitHub", false, true, design, 1);

    widgets::draw_row_labels(canvas, r2, 312.0, "Username / email", None, design);
    widgets::draw_text_field(canvas, ui, "vp:user", Rect::new(r2.right() - 312.0, r2.y + 4.0, 300.0, 28.0), &mut app.vault.pw_user, "optional", false, true, design, 1);

    widgets::draw_row_labels(canvas, r3, 312.0, "Password", None, design);
    let show_pw = app.vault.pw_generated || app.vault.pw_show_secret;
    widgets::draw_text_field(canvas, ui, "vp:pass", Rect::new(r3.right() - 312.0, r3.y + 4.0, 266.0, 28.0), &mut app.vault.pw_secret, "Type or generate", true, show_pw, design, 1);
    let gen_r = Rect::new(r3.right() - 40.0, r3.y + 4.0, 28.0, 28.0);
    canvas.fill_circle(gen_r.cx(), gen_r.cy(), 14.0, if ui.is_hovered("vp:gen") { theme::FILL_3 } else { theme::FILL_2 });
    canvas.draw_icon(IconId::ArrowsClockwise, IconWeight::Bold, gen_r.cx(), gen_r.cy(), 13.0, theme::LABEL_2);
    ui.click_tip("vp:gen", gen_r, Action::VaultGeneratePassword, "Generate password");

    // Generator controls bar
    canvas.draw_text("Length", Rect::new(r4.x + 12.0, r4.y, 44.0, 36.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    widgets::draw_slider(canvas, ui, "vp:len", Rect::new(r4.x + 60.0, r4.y + 8.0, 96.0, 20.0), app.persisted.vault_generator.length as f32, 8.0, 64.0, 1.0, SliderTarget::VaultGenLen);
    canvas.draw_text(&format!("{}", app.persisted.vault_generator.length), Rect::new(r4.x + 162.0, r4.y, 20.0, 36.0), theme::caption(design).tabular(), theme::LABEL_2, Align::Left, VAlign::Middle);
    canvas.draw_text("Digits", Rect::new(r4.x + 210.0, r4.y, 40.0, 36.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    widgets::draw_switch(canvas, ui, "vp:dig", r4.x + 252.0, r4.y + 9.0, app.persisted.vault_generator.digits, Action::VaultGenDigitsToggle);
    canvas.draw_text("Symbols", Rect::new(r4.x + 310.0, r4.y, 54.0, 36.0), theme::caption(design), theme::LABEL_3, Align::Left, VAlign::Middle);
    widgets::draw_switch(canvas, ui, "vp:sym", r4.x + 364.0, r4.y + 9.0, app.persisted.vault_generator.symbols, Action::VaultGenSymbolsToggle);

    // Footer: strength meter + Cancel + Save/Add
    let fy = body.bottom() - 28.0;
    let bits = strength_bits(&app.vault.pw_secret.text);
    if bits > 0 {
        let (col, lbl) = if bits >= 80 { (theme::GREEN, "Strong") } else if bits >= 55 { (theme::ORANGE, "Fair") } else { (theme::RED, "Weak") };
        widgets::draw_meter(canvas, Rect::new(body.x, fy + 12.0, 56.0, 4.0), bits.min(100) as f32, Some(col));
        canvas.draw_text(lbl, Rect::new(body.x + 64.0, fy, 60.0, 28.0), theme::caption(design), col, Align::Left, VAlign::Middle);
    }
    let save_lbl = if app.vault.pw_edit_id.is_some() { "Save" } else { "Add" };
    let sw = widgets::measure_button(canvas, save_lbl, false, design);
    let cw = widgets::measure_button(canvas, "Cancel", false, design);
    let can_save = !app.vault.pw_name.text.trim().is_empty() && !app.vault.pw_secret.text.is_empty();
    widgets::draw_button(canvas, ui, "vp:cancel", Rect::new(body.right() - sw - 6.0 - cw, fy, cw, 28.0), "Cancel", None, false, false, design, Action::VaultCancelFlow);
    widgets::draw_button(canvas, ui, "vp:save", Rect::new(body.right() - sw, fy, sw, 28.0), save_lbl, None, true, !can_save, design, Action::VaultSavePassword);
}

fn draw_totp_form(canvas: &mut Canvas<'_>, ui: &mut UiFrame, app: &mut App, rect: Rect, design: crate::state::DesignMode) {
    let body = Rect::new(rect.x + 16.0, rect.y + 4.0, rect.w - 32.0, rect.h - 12.0);
    // QR banner
    let ban = Rect::new(body.x, body.y, body.w, 56.0);
    canvas.fill_rrect(ban, theme::RADIUS_MD, theme::FILL_1);
    let has_scan = app.vault.totp_scan.is_some();
    let ic_box = Rect::new(ban.x + 12.0, ban.cy() - 16.0, 32.0, 32.0);
    canvas.fill_rrect(ic_box, 9.0, if has_scan { theme::GREEN.with_alpha(0.15) } else { theme::FILL_2 });
    canvas.draw_icon(if has_scan { IconId::Check } else { IconId::QrCode }, IconWeight::Bold, ic_box.cx(), ic_box.cy(), 16.0, if has_scan { theme::GREEN } else { theme::LABEL_2 });
    let t_title = if has_scan { "QR code found" } else { "Paste a QR code with Ctrl+V" };
    let t_sub = if let Some(err) = &app.vault.totp_scan_err {
        (err.clone(), theme::RED)
    } else if let Some(sc) = &app.vault.totp_scan {
        let mut p = Vec::new();
        if !sc.issuer.is_empty() { p.push(sc.issuer.clone()); }
        if !sc.account.is_empty() { p.push(sc.account.clone()); }
        (if p.is_empty() { "Key added".into() } else { p.join(" · ") }, theme::LABEL_3)
    } else {
        ("Screenshot with Win+Shift+S, then paste here".into(), theme::LABEL_3)
    };
    canvas.draw_text(t_title, Rect::new(ic_box.right() + 12.0, ban.y + 11.0, ban.w - 150.0, 16.0), theme::footnote(design).weight(500), theme::LABEL, Align::Left, VAlign::Middle);
    canvas.draw_text(&t_sub.0, Rect::new(ic_box.right() + 12.0, ban.y + 28.0, ban.w - 150.0, 14.0), theme::caption(design), t_sub.1, Align::Left, VAlign::Middle);

    if has_scan {
        let bw = widgets::measure_button(canvas, "Discard", false, design);
        widgets::draw_button(canvas, ui, "vt:disc", Rect::new(ban.right() - 12.0 - bw, ban.cy() - 14.0, bw, 28.0), "Discard", None, false, false, design, Action::VaultDiscardScan);
    } else {
        let bw = widgets::measure_button(canvas, "Paste", true, design);
        widgets::draw_button(canvas, ui, "vt:scan", Rect::new(ban.right() - 12.0 - bw, ban.cy() - 14.0, bw, 28.0), "Paste", Some(IconId::ClipboardText), false, app.vault.totp_busy, design, Action::VaultScanQr);
    }

    // Fields
    let rows = if has_scan { 1 } else { 3 };
    let card = Rect::new(body.x, ban.bottom() + 10.0, body.w, rows as f32 * 36.0);
    widgets::draw_group_card(canvas, card);
    let r1 = Rect::new(card.x, card.y, card.w, 36.0);
    let name_hint = app.vault.totp_scan.as_ref().filter(|s| !s.issuer.is_empty()).map(|s| format!("Suggestion: {}", s.issuer));
    widgets::draw_row_labels(canvas, r1, 312.0, "Name", name_hint.as_deref(), design);
    widgets::draw_text_field(canvas, ui, "vt:name", Rect::new(r1.right() - 312.0, r1.y + 4.0, 300.0, 28.0), &mut app.vault.totp_name, "e.g. GitHub", false, true, design, 1);

    if !has_scan {
        let r2 = Rect::new(card.x, card.y + 36.0, card.w, 36.0);
        let r3 = Rect::new(card.x, card.y + 72.0, card.w, 36.0);
        canvas.fill_rect(Rect::new(card.x, r1.bottom() - 1.0, card.w, 1.0), theme::SEPARATOR);
        canvas.fill_rect(Rect::new(card.x, r2.bottom() - 1.0, card.w, 1.0), theme::SEPARATOR);
        widgets::draw_row_labels(canvas, r2, 312.0, "Key", None, design);
        widgets::draw_text_field(canvas, ui, "vt:sec", Rect::new(r2.right() - 312.0, r2.y + 4.0, 300.0, 28.0), &mut app.vault.totp_secret, "Base32 or otpauth://", true, app.vault.totp_show_secret, design, 1);
        widgets::draw_row_labels(canvas, r3, 312.0, "Account", None, design);
        widgets::draw_text_field(canvas, ui, "vt:acc", Rect::new(r3.right() - 312.0, r3.y + 4.0, 300.0, 28.0), &mut app.vault.totp_account, "optional", false, true, design, 1);
    }

    let fy = body.bottom() - 28.0;
    let can_save = !app.vault.totp_name.text.trim().is_empty() && (has_scan || !app.vault.totp_secret.text.trim().is_empty());
    let sw = widgets::measure_button(canvas, "Add", false, design);
    let cw = widgets::measure_button(canvas, "Cancel", false, design);
    widgets::draw_button(canvas, ui, "vt:cancel", Rect::new(body.right() - sw - 6.0 - cw, fy, cw, 28.0), "Cancel", None, false, false, design, Action::VaultCancelFlow);
    widgets::draw_button(canvas, ui, "vt:save", Rect::new(body.right() - sw, fy, sw, 28.0), "Add", None, true, !can_save, design, Action::VaultSaveTotp);
}
