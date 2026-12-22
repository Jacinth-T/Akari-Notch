//! Display: which monitor the notch sits on and whether it hides during fullscreen.

use std::cell::Cell;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect, IsZoomed,
    SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNA,
};

use crate::app_ctx::{AppContext, AppEvent};

const POLL: Duration = Duration::from_millis(400);

thread_local! {
    static IN_PLACE_HWND: Cell<bool> = const { Cell::new(false) };
}

struct PlaceGuard;

impl Drop for PlaceGuard {
    fn drop(&mut self) {
        IN_PLACE_HWND.with(|f| f.set(false));
    }
}

pub fn is_placing() -> bool {
    IN_PLACE_HWND.with(|f| f.get())
}

/// Converts a Win32 monitor DPI value to a logical-to-physical scale factor.
pub fn dpi_to_scale(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        (dpi as f32 / 96.0).max(0.5)
    }
}

/// Converts logical canvas dimensions (e.g. 760x560) to physical pixels at `scale`.
pub fn scaled_size(logical_w: f64, logical_h: f64, scale: f64) -> (i32, i32) {
    let s = if scale.is_finite() { scale.max(0.5) } else { 1.0 };
    let w = (logical_w * s).round().max(1.0) as i32;
    let h = (logical_h * s).round().max(1.0) as i32;
    (w, h)
}

/// Computes `(x, y, w, h)` in physical pixels centered flush to the top of a monitor.
pub fn compute_placement(
    mon_left: i32,
    mon_top: i32,
    mon_w: i32,
    logical_w: f64,
    logical_h: f64,
    scale: f64,
    offset_dip: f64,
) -> (i32, i32, i32, i32) {
    let s = if scale.is_finite() { scale.max(0.5) } else { 1.0 };
    let (w, h) = scaled_size(logical_w, logical_h, s);
    let free = (mon_w - w).max(0);
    let shift = if offset_dip.is_finite() {
        ((offset_dip * s).round() as i32).clamp(-free / 2, free / 2)
    } else {
        0
    };
    (mon_left + free / 2 + shift, mon_top, w, h)
}

#[derive(Default)]
pub struct DisplayState {
    config: Mutex<Config>,
    dialog_open: std::sync::atomic::AtomicUsize,
}

impl DisplayState {
    pub fn set_dialog_open(&self, open: bool) {
        if open {
            self.dialog_open.fetch_add(1, Ordering::Relaxed);
        } else {
            let _ = self.dialog_open.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                Some(v.saturating_sub(1))
            });
        }
    }

    pub fn is_dialog_open(&self) -> bool {
        self.dialog_open.load(Ordering::Relaxed) > 0
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub hide_fullscreen: bool,
    pub monitor: Option<String>,
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub gaming: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
}

struct EnumMonitor {
    name: String,
    primary: bool,
    rect: RECT,
    scale: f64,
}

unsafe extern "system" fn enum_monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<EnumMonitor>);
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
        let len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..len]);
        let primary = (info.monitorInfo.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_to_scale(dpi_x) as f64;
        list.push(EnumMonitor {
            name,
            primary,
            rect: info.monitorInfo.rcMonitor,
            scale,
        });
    }
    BOOL(1)
}

fn enumerate_monitors() -> Vec<EnumMonitor> {
    let mut list: Vec<EnumMonitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor_cb),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list
}

pub fn display_monitors() -> Vec<MonitorInfo> {
    enumerate_monitors()
        .into_iter()
        .map(|m| MonitorInfo {
            name: m.name,
            primary: m.primary,
            width: ((m.rect.right - m.rect.left) as f64 / m.scale).round() as u32,
            height: ((m.rect.bottom - m.rect.top) as f64 / m.scale).round() as u32,
        })
        .collect()
}

pub fn set_config(config: Config, state: &DisplayState) {
    *state.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
}

/// Returns `(x, y, w, h, scale)` for the configured monitor (primary otherwise).
pub fn target_placement(
    state: &DisplayState,
    logical_w: f64,
    logical_h: f64,
) -> Option<(i32, i32, i32, i32, f32)> {
    let (wanted, offset) = {
        let c = state.config.lock().unwrap_or_else(|e| e.into_inner());
        (c.monitor.clone(), c.offset)
    };
    let monitors = enumerate_monitors();
    let target = wanted
        .and_then(|name| monitors.iter().find(|m| m.name == name))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())?;
    let (x, y, w, h) = compute_placement(
        target.rect.left,
        target.rect.top,
        target.rect.right - target.rect.left,
        logical_w,
        logical_h,
        target.scale,
        offset,
    );
    Some((x, y, w, h, target.scale as f32))
}

pub fn display_apply(config: Config, ctx: &AppContext) {
    let moved = {
        let cur = ctx.display.config.lock().unwrap_or_else(|e| e.into_inner());
        cur.monitor != config.monitor || cur.offset != config.offset
    };
    set_config(config, &ctx.display);
    if moved {
        if let Some(hwnd) = ctx.hwnd() {
            place_hwnd(hwnd, &ctx.display);
        }
    }
}

/// Preserves the configured horizontal offset only on the configured monitor.
pub fn offset_for_monitor(
    config_monitor: Option<&str>,
    target_monitor: &str,
    configured_offset: f64,
    target_is_primary: bool,
) -> f64 {
    match config_monitor {
        Some(name) if name == target_monitor => configured_offset,
        None if target_is_primary => configured_offset,
        _ => 0.0,
    }
}

/// Repositions the notch onto the monitor implied by a `WM_DPICHANGED` suggested rect
/// (or the window's current monitor), keeping it flush-top and centered at `scale`.
pub fn place_on_suggested_monitor(
    hwnd: HWND,
    suggested: Option<RECT>,
    scale: f32,
    state: &DisplayState,
) {
    if is_placing() {
        return;
    }
    IN_PLACE_HWND.with(|f| f.set(true));
    let _guard = PlaceGuard;

    let (wanted, configured_offset) = {
        let c = state.config.lock().unwrap_or_else(|e| e.into_inner());
        (c.monitor.clone(), c.offset)
    };
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    let ok = unsafe {
        let hmon = match suggested {
            Some(sr) => MonitorFromRect(&sr, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        };
        GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO).as_bool()
    };
    if !ok {
        return;
    }
    let len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    let name = String::from_utf16_lossy(info.szDevice.get(..len).unwrap_or(&[]));
    let primary = (info.monitorInfo.dwFlags & 1) != 0;
    let offset = offset_for_monitor(wanted.as_deref(), &name, configured_offset, primary);
    let m = info.monitorInfo.rcMonitor;
    let (x, y, w, h) = compute_placement(
        m.left,
        m.top,
        m.right - m.left,
        760.0,
        560.0,
        scale as f64,
        offset,
    );
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }
}

/// Centered and flush at the top of the chosen monitor (primary otherwise).
pub fn place_hwnd(hwnd: HWND, state: &DisplayState) {
    if is_placing() {
        return;
    }
    IN_PLACE_HWND.with(|f| f.set(true));
    let _guard = PlaceGuard;

    let Some((x, y, w, h, _scale)) = target_placement(state, 760.0, 560.0) else {
        return;
    };

    // Set up to twice so size settles after crossing a DPI boundary.
    for _ in 0..2 {
        let mut wr = RECT::default();
        let have_rect = unsafe { GetWindowRect(hwnd, &mut wr).is_ok() };
        if have_rect
            && wr.left == x
            && wr.top == y
            && (wr.right - wr.left) == w
            && (wr.bottom - wr.top) == h
        {
            break;
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
    }
}

pub fn set_always_on_top(hwnd: HWND, on_top: bool) {
    use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn monitor_scale_for_hwnd(hwnd: HWND) -> f32 {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        dpi_to_scale(dpi_x)
    }
}

pub fn spawn(ctx: Arc<AppContext>) {
    thread::Builder::new()
        .name("notch-display".into())
        .spawn(move || {
            let mut hidden = false;
            let mut last_fullscreen = false;
            let mut last_foreground = HWND::default();
            loop {
                thread::sleep(POLL);
                let Some(own) = ctx.hwnd() else { continue };
                if ctx.display.is_dialog_open() {
                    continue;
                }
                let (hide_fullscreen, gaming) = {
                    let c = ctx.display.config.lock().unwrap();
                    (c.hide_fullscreen, c.gaming)
                };
                let foreground = unsafe { GetForegroundWindow() };
                let fullscreen = foreground != own && covers_monitor(foreground, own);
                if fullscreen != last_fullscreen {
                    last_fullscreen = fullscreen;
                    ctx.emit(AppEvent::Fullscreen(fullscreen));
                }
                let hide = hide_fullscreen && !gaming && fullscreen;

                if hide != hidden {
                    hidden = hide;
                    unsafe {
                        if hidden {
                            let _ = ShowWindow(own, SW_HIDE);
                        } else {
                            let _ = ShowWindow(own, SW_SHOWNA);
                            set_always_on_top(own, true);
                            ctx.hit_test.refresh();
                        }
                    }
                }
                if !hidden && foreground != last_foreground {
                    set_always_on_top(own, true);
                }
                last_foreground = foreground;
            }
        })
        .ok();
}

fn covers_monitor(hwnd: HWND, own: HWND) -> bool {
    if hwnd.is_invalid() || is_desktop(hwnd) || unsafe { IsZoomed(hwnd) }.as_bool() {
        return false;
    }
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor != MonitorFromWindow(own, MONITOR_DEFAULTTONEAREST) {
            return false;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        if !GetMonitorInfoW(monitor, &mut info).as_bool() || GetWindowRect(hwnd, &mut rect).is_err()
        {
            return false;
        }
        let m = info.rcMonitor;
        rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
    }
}

fn is_desktop(hwnd: HWND) -> bool {
    unsafe {
        if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return true;
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..len]);
        matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{compute_placement, dpi_to_scale, scaled_size};

    #[test]
    fn scaling_and_placement_across_dpi_percentages() {
        let cases = [
            (96u32, 1.0f32, 760, 560),
            (120u32, 1.25f32, 950, 700),
            (144u32, 1.5f32, 1140, 840),
            (192u32, 2.0f32, 1520, 1120),
        ];
        for (dpi, expected_scale, expected_w, expected_h) in cases {
            let scale = dpi_to_scale(dpi);
            assert!((scale - expected_scale).abs() < 1e-6);
            assert_eq!(scaled_size(760.0, 560.0, scale as f64), (expected_w, expected_h));

            // Centered on a 1920px-wide primary monitor.
            let (x, y, w, h) = compute_placement(0, 0, 1920, 760.0, 560.0, scale as f64, 0.0);
            assert_eq!((w, h), (expected_w, expected_h));
            assert_eq!(x, (1920 - expected_w) / 2);
            assert_eq!(y, 0);

            // Clamped offset on a secondary monitor positioned at x = -1920.
            let (sx, sy, sw, sh) =
                compute_placement(-1920, 100, 1920, 760.0, 560.0, scale as f64, 9999.0);
            let free = 1920 - expected_w;
            assert_eq!((sw, sh), (expected_w, expected_h));
            assert_eq!(sx, -1920 + free / 2 + free / 2);
            assert_eq!(sy, 100);
        }

        assert!((dpi_to_scale(0) - 1.0).abs() < 1e-6);
        assert_eq!(scaled_size(760.0, 560.0, f64::NAN), (760, 560));
        assert_eq!(
            compute_placement(1920, 0, 2560, 760.0, 560.0, 1.0, f64::NAN),
            (1920 + (2560 - 760) / 2, 0, 760, 560)
        );
    }

    #[test]
    fn offset_only_applies_to_configured_monitor() {
        use super::offset_for_monitor;
        assert_eq!(
            offset_for_monitor(Some("\\\\.\\DISPLAY1"), "\\\\.\\DISPLAY1", 30.0, true),
            30.0
        );
        assert_eq!(
            offset_for_monitor(Some("\\\\.\\DISPLAY1"), "\\\\.\\DISPLAY5", 30.0, false),
            0.0
        );
        assert_eq!(offset_for_monitor(None, "\\\\.\\DISPLAY1", -20.0, true), -20.0);
        assert_eq!(offset_for_monitor(None, "\\\\.\\DISPLAY5", -20.0, false), 0.0);
    }
}
