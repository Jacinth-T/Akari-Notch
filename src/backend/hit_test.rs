//! Click-through for the transparent notch window via Win32 WS_EX_TRANSPARENT.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, GWL_EXSTYLE,
    WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

use crate::app_ctx::{AppContext, AppEvent};
use crate::backend::display::monitor_scale_for_hwnd;

#[derive(Clone, Copy, Default, Debug)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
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

#[derive(Default)]
pub struct HitState {
    rect: Mutex<HitRect>,
    pinned: Mutex<bool>,
    refresh: AtomicBool,
    passthrough: AtomicBool,
}

impl HitState {
    pub fn refresh(&self) {
        self.refresh.store(true, Ordering::Relaxed);
    }

    pub fn set_hit_rect(&self, rect: HitRect) {
        *self.rect.lock().unwrap() = rect;
    }

    pub fn set_passthrough(&self, on: bool) {
        self.passthrough.store(on, Ordering::Relaxed);
    }

    pub fn set_pinned(&self, pinned: bool) {
        *self.pinned.lock().unwrap() = pinned;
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
const EXIT_CLICKS: u32 = 3;
const CLICK_GAP: Duration = Duration::from_millis(450);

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
            let (mut clicks, mut last_click) = (0u32, Instant::now());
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
                let x = (pt.x - wr.left) as f64 / scale;
                let y = (pt.y - wr.top) as f64 / scale;
                let rect = *state.rect.lock().unwrap_or_else(|e| e.into_inner());
                let dragging =
                    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
                let passthrough = state.passthrough.load(Ordering::Relaxed);

                let dx = (rect.x - x).max(x - (rect.x + rect.w)).max(0.0);
                let dy = (rect.y - y).max(y - (rect.y + rect.h)).max(0.0);
                far = !dragging && !was_down && dx.hypot(dy) > FAR;

                if passthrough {
                    if dragging && !was_down && rect.contains(x, y) {
                        clicks = if last_click.elapsed() <= CLICK_GAP {
                            clicks + 1
                        } else {
                            1
                        };
                        last_click = Instant::now();
                        if clicks >= EXIT_CLICKS {
                            clicks = 0;
                            ctx.emit(AppEvent::FocusExit);
                        }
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
