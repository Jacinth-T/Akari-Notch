//! Click-through for the transparent notch window via Win32 WS_EX_TRANSPARENT.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW,
    GWL_EXSTYLE, SM_CXDOUBLECLK, SM_CYDOUBLECLK, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

use crate::app_ctx::{AppContext, AppEvent};
use crate::backend::display::monitor_scale_for_hwnd;

pub const HIT_PAD_X: f32 = 16.0;
pub const HIT_PAD_BOTTOM: f32 = 12.0;
pub const HIT_PAD_TIGHT: f32 = 4.0;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Computes the logical-DIP stay-open / click-through hit rect around the drawn notch body,
/// matching `main:src/notch/Notch.tsx` (`px-4 pb-3` = 16 px sides, 12 px bottom; `px-1 pb-1` = 4 px in line mode).
pub fn compute_hit_rect(
    canvas_w: f32,
    body_w: f32,
    body_h: f32,
    tight_hit: bool,
    sticky_min_h: Option<f32>,
) -> HitRect {
    let pad_x = if tight_hit { HIT_PAD_TIGHT } else { HIT_PAD_X };
    let pad_b = if tight_hit { HIT_PAD_TIGHT } else { HIT_PAD_BOTTOM };
    let x = ((canvas_w - body_w) * 0.5 - pad_x) as f64;
    let w = (body_w + pad_x * 2.0).max(0.0) as f64;
    let h = (body_h + pad_b).max(sticky_min_h.unwrap_or(0.0)).max(0.0) as f64;
    HitRect { x, y: 0.0, w, h }
}

/// Converts a physical screen cursor position to window-relative logical DIPs at `scale`.
pub fn cursor_to_logical(cursor_x: i32, cursor_y: i32, win_left: i32, win_top: i32, scale: f64) -> (f64, f64) {
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    ((cursor_x - win_left) as f64 / s, (cursor_y - win_top) as f64 / s)
}

impl HitRect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    fn grown(&self) -> HitRect {
        HitRect {
            x: self.x - DROP_MARGIN,
            y: self.y,
            w: self.w + DROP_MARGIN * 2.0,
            h: self.h + DROP_MARGIN,
        }
    }
}

const DROP_MARGIN: f64 = 48.0;
const DRAG_START: f64 = 6.0;

pub const FOCUS_CLICKS: u32 = 3;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct ClickState {
    pub count: u32,
    pub last_ms: Option<u64>,
    pub last_x: f64,
    pub last_y: f64,
}

/// Pure triple-click detector.
/// Counts consecutive clicks within `max_gap_ms` and `(max_dx, max_dy)` per axis;
/// resets after firing on `FOCUS_CLICKS` (3).
pub fn step_triple_click(
    state: ClickState,
    now_ms: u64,
    x: f64,
    y: f64,
    max_gap_ms: u32,
    max_dx: f64,
    max_dy: f64,
) -> (ClickState, bool) {
    let within_time = state
        .last_ms
        .is_some_and(|prev| now_ms.saturating_sub(prev) <= max_gap_ms as u64);
    let tol_x = if max_dx.is_finite() && max_dx >= 0.0 { max_dx } else { 0.0 };
    let tol_y = if max_dy.is_finite() && max_dy >= 0.0 { max_dy } else { 0.0 };
    let within_dist = (x - state.last_x).abs() <= tol_x && (y - state.last_y).abs() <= tol_y;
    let next_count = if within_time && within_dist {
        state.count.saturating_add(1)
    } else {
        1
    };
    if next_count >= FOCUS_CLICKS {
        (ClickState::default(), true)
    } else {
        (
            ClickState {
                count: next_count,
                last_ms: Some(now_ms),
                last_x: x,
                last_y: y,
            },
            false,
        )
    }
}

pub fn monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Returns `(double_click_time_ms, max_dx_px, max_dy_px)` from Windows metrics.
pub fn system_click_params() -> (u32, f64, f64) {
    let time_ms = unsafe { GetDoubleClickTime() }.max(100);
    let dx = unsafe { GetSystemMetrics(SM_CXDOUBLECLK) }.max(4) as f64;
    let dy = unsafe { GetSystemMetrics(SM_CYDOUBLECLK) }.max(4) as f64;
    (time_ms, dx, dy)
}

#[derive(Default)]
pub struct HitState {
    rect: Mutex<HitRect>,
    focus_rect: Mutex<HitRect>,
    pinned: Mutex<bool>,
    refresh: AtomicBool,
    passthrough: AtomicBool,
}

impl HitState {
    pub fn refresh(&self) {
        self.refresh.store(true, Ordering::Relaxed);
    }

    pub fn set_hit_rect(&self, rect: HitRect) {
        *self.rect.lock().unwrap_or_else(|e| e.into_inner()) = rect;
    }

    pub fn set_focus_rect(&self, rect: HitRect) {
        *self.focus_rect.lock().unwrap_or_else(|e| e.into_inner()) = rect;
    }

    pub fn set_passthrough(&self, on: bool) {
        self.passthrough.store(on, Ordering::Relaxed);
    }

    pub fn set_pinned(&self, pinned: bool) {
        *self.pinned.lock().unwrap_or_else(|e| e.into_inner()) = pinned;
    }
}

pub fn set_ignore_cursor_events(hwnd: HWND, ignore: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as isize;
        let want = if ignore {
            ex | WS_EX_LAYERED.0 as isize | WS_EX_TRANSPARENT.0 as isize
        } else {
            (ex | WS_EX_LAYERED.0 as isize) & !(WS_EX_TRANSPARENT.0 as isize)
        };
        if want != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
        }
    }
}

const POLL: Duration = Duration::from_millis(16);
const POLL_FAR: Duration = Duration::from_millis(50);
const FAR: f64 = 160.0;

pub fn spawn(ctx: Arc<AppContext>) {
    thread::Builder::new()
        .name("notch-hit-test".into())
        .spawn(move || {
            let mut last_inside: Option<bool> = None;
            let mut last_ignore: Option<bool> = None;
            let mut last_scale: Option<f64> = None;
            let mut was_down = false;
            let mut drag_from: Option<(f64, f64)> = None;
            let mut drag_active = false;
            let mut click_state = ClickState::default();
            let mut far = false;

            loop {
                thread::sleep(if far { POLL_FAR } else { POLL });
                far = false;
                let Some(hwnd) = ctx.hwnd() else { continue };
                let state = &ctx.hit_test;
                if state.refresh.swap(false, Ordering::Relaxed) {
                    last_ignore = None;
                }

                let mut pt = POINT::default();
                let mut wr = RECT::default();
                unsafe {
                    if GetCursorPos(&mut pt).is_err() || GetWindowRect(hwnd, &mut wr).is_err() {
                        continue;
                    }
                }
                let scale = monitor_scale_for_hwnd(hwnd) as f64;
                if last_scale.is_none_or(|prev| (scale - prev).abs() >= 0.001) {
                    last_scale = Some(scale);
                    last_ignore = None;
                }
                let (x, y) = cursor_to_logical(pt.x, pt.y, wr.left, wr.top, scale);
                let rect = *state.rect.lock().unwrap_or_else(|e| e.into_inner());
                let dragging =
                    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
                let passthrough = state.passthrough.load(Ordering::Relaxed);

                let dx = (rect.x - x).max(x - (rect.x + rect.w)).max(0.0);
                let dy = (rect.y - y).max(y - (rect.y + rect.h)).max(0.0);
                far = !dragging && !was_down && dx.hypot(dy) > FAR;

                if passthrough {
                    let focus_rect = *state.focus_rect.lock().unwrap_or_else(|e| e.into_inner());
                    let exit_hit = if focus_rect.w > 0.0 && focus_rect.h > 0.0 {
                        focus_rect
                    } else {
                        rect
                    };
                    if dragging && !was_down && exit_hit.contains(x, y) {
                        let (gap_ms, max_dx, max_dy) = system_click_params();
                        let (next, fired) = step_triple_click(
                            click_state,
                            monotonic_ms(),
                            pt.x as f64,
                            pt.y as f64,
                            gap_ms,
                            max_dx,
                            max_dy,
                        );
                        click_state = next;
                        if fired {
                            ctx.emit(AppEvent::FocusExit);
                        }
                    } else if dragging && !was_down {
                        click_state = ClickState::default();
                    }
                    was_down = dragging;
                    if last_ignore != Some(true) {
                        set_ignore_cursor_events(hwnd, true);
                        last_ignore = Some(true);
                    }
                    if last_inside != Some(false) {
                        ctx.emit(AppEvent::Hover(false));
                        last_inside = Some(false);
                    }
                    continue;
                }
                click_state = ClickState::default();

                if dragging && !was_down {
                    drag_from = (!rect.grown().contains(x, y)).then_some((x, y));
                    drag_active = false;
                } else if !dragging {
                    drag_from = None;
                    drag_active = false;
                }
                if let Some((fx, fy)) = drag_from {
                    drag_active |= (x - fx).hypot(y - fy) > DRAG_START;
                }
                was_down = dragging;

                let inside = if drag_active { rect.grown() } else { rect }.contains(x, y);
                let ignore = !inside && !*state.pinned.lock().unwrap_or_else(|e| e.into_inner());

                if last_ignore != Some(ignore) {
                    set_ignore_cursor_events(hwnd, ignore);
                    if crate::perf::enabled() {
                        let pin = *state.pinned.lock().unwrap_or_else(|e| e.into_inner());
                        crate::perf::log(&format!(
                            "HIT ignore={ignore} inside={inside} pinned={pin} drag={dragging} cur=({x:.1},{y:.1}) rect=({:.1},{:.1},{:.1},{:.1}) scale={scale:.2}",
                            rect.x, rect.y, rect.w, rect.h
                        ));
                    }
                    last_ignore = Some(ignore);
                }
                if last_inside != Some(inside) {
                    ctx.emit(AppEvent::Hover(inside));
                    last_inside = Some(inside);
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod fix_d_hit_rect_tests {
    use super::{compute_hit_rect, cursor_to_logical, HIT_PAD_BOTTOM, HIT_PAD_TIGHT, HIT_PAD_X};

    #[test]
    fn hit_rect_padding_and_scale_match_all_dpis() {
        let r = compute_hit_rect(760.0, 520.0, 252.0, false, None);
        assert_eq!((r.x, r.y, r.w, r.h), (104.0, 0.0, 552.0, 264.0));
        assert_eq!(r.x, ((760.0 - 520.0) * 0.5 - HIT_PAD_X) as f64);
        assert_eq!(r.h, (252.0 + HIT_PAD_BOTTOM) as f64);

        let tight = compute_hit_rect(760.0, 150.0, 5.0, true, None);
        assert_eq!((tight.x, tight.w, tight.h), (301.0, 158.0, (5.0 + HIT_PAD_TIGHT) as f64));

        let sticky = compute_hit_rect(760.0, 520.0, 192.0, false, Some(452.0));
        assert_eq!(sticky.h, 452.0);

        for scale in [1.0_f64, 1.25, 1.5, 2.0] {
            let win_left = 100;
            let win_top = 0;
            let left_inside = win_left + (r.x * scale).ceil() as i32;
            let left_outside = win_left + (r.x * scale).floor() as i32 - 1;
            let right_inside = win_left + ((r.x + r.w) * scale).floor() as i32;
            let right_outside = win_left + ((r.x + r.w) * scale).ceil() as i32 + 1;
            let bottom_inside = win_top + (r.h * scale).floor() as i32;
            let bottom_outside = win_top + (r.h * scale).ceil() as i32 + 1;

            let (lx_in, ly) = cursor_to_logical(left_inside, bottom_inside, win_left, win_top, scale);
            let (lx_out, _) = cursor_to_logical(left_outside, bottom_inside, win_left, win_top, scale);
            let (rx_in, _) = cursor_to_logical(right_inside, bottom_inside, win_left, win_top, scale);
            let (rx_out, _) = cursor_to_logical(right_outside, bottom_inside, win_left, win_top, scale);
            let (_, by_out) = cursor_to_logical(left_inside, bottom_outside, win_left, win_top, scale);

            assert!(r.contains(lx_in, ly), "scale={scale} left/bottom inside");
            assert!(!r.contains(lx_out, ly), "scale={scale} left outside");
            assert!(r.contains(rx_in, ly), "scale={scale} right inside");
            assert!(!r.contains(rx_out, ly), "scale={scale} right outside");
            assert!(!r.contains(lx_in, by_out), "scale={scale} bottom outside");
        }
    }

    #[test]
    fn triple_click_tracks_time_distance_and_resets() {
        use super::{step_triple_click, ClickState};

        // Three clicks within time and distance fire.
        let (s, fired) = step_triple_click(ClickState::default(), 1000, 100.0, 20.0, 500, 4.0, 4.0);
        assert!(!fired);
        assert_eq!(s.count, 1);
        let (s, fired) = step_triple_click(s, 1180, 102.0, 21.0, 500, 4.0, 4.0);
        assert!(!fired);
        assert_eq!(s.count, 2);
        let (s, fired) = step_triple_click(s, 1360, 101.0, 20.0, 500, 4.0, 4.0);
        assert!(fired);
        assert_eq!(s, ClickState::default());

        // Counter resets after firing: a quick 4th click starts a new sequence at count 1.
        let (s, fired) = step_triple_click(s, 1450, 101.0, 20.0, 500, 4.0, 4.0);
        assert!(!fired);
        assert_eq!(s.count, 1);

        // Slow 3rd click does not fire and restarts at 1.
        let (s, fired) = step_triple_click(ClickState::default(), 2000, 50.0, 10.0, 400, 4.0, 4.0);
        let (s, fired2) = step_triple_click(s, 2200, 50.0, 10.0, 400, 4.0, 4.0);
        assert!(!fired && !fired2);
        let (s, fired) = step_triple_click(s, 2700, 50.0, 10.0, 400, 4.0, 4.0);
        assert!(!fired);
        assert_eq!(s.count, 1);

        // Moved click does not fire and restarts at 1.
        let (s, _) = step_triple_click(ClickState::default(), 3000, 50.0, 10.0, 500, 4.0, 4.0);
        let (s, _) = step_triple_click(s, 3150, 51.0, 11.0, 500, 4.0, 4.0);
        let (s, fired) = step_triple_click(s, 3300, 70.0, 11.0, 500, 4.0, 4.0);
        assert!(!fired);
        assert_eq!(s.count, 1);
    }
}
