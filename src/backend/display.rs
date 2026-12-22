//! Display: which monitor the notch sits on and whether it hides during fullscreen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect, IsZoomed,
    SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNA,
};

use crate::app_ctx::{AppContext, AppEvent};

const POLL: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct DisplayState {
    config: Mutex<Config>,
    dialog_open: AtomicBool,
}

impl DisplayState {
    pub fn set_dialog_open(&self, open: bool) {
        self.dialog_open.store(open, Ordering::Relaxed);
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
        let scale = (dpi_x as f64 / 96.0).max(0.5);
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

pub fn display_apply(config: Config, ctx: &AppContext) {
    let moved = {
        let cur = ctx.display.config.lock().unwrap();
        cur.monitor != config.monitor || cur.offset != config.offset
    };
    *ctx.display.config.lock().unwrap() = config;
    if moved {
        if let Some(hwnd) = ctx.hwnd() {
            place_hwnd(hwnd, &ctx.display);
        }
    }
}

/// Centered and flush at the top of the chosen monitor (primary otherwise).
pub fn place_hwnd(hwnd: HWND, state: &DisplayState) {
    let (wanted, offset) = {
        let c = state.config.lock().unwrap();
        (c.monitor.clone(), c.offset)
    };
    let monitors = enumerate_monitors();
    let target = wanted
        .and_then(|name| monitors.iter().find(|m| m.name == name))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first());
    let Some(m) = target else { return };

    let prev_dpi = unsafe { GetDpiForWindow(hwnd) };
    let target_dpi = (m.scale * 96.0).round() as u32;
    let passes = if prev_dpi != 0 && prev_dpi != target_dpi { 2 } else { 1 };

    for _ in 0..passes {
        let w = (760.0 * m.scale).round() as i32;
        let h = (560.0 * m.scale).round() as i32;
        let mon_w = m.rect.right - m.rect.left;
        let free = (mon_w - w).max(0);
        let shift = ((offset * m.scale) as i32).clamp(-free / 2, free / 2);
        let x = m.rect.left + free / 2 + shift;
        let y = m.rect.top;
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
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
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

pub fn monitor_scale_for_hwnd(hwnd: HWND) -> f32 {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (dpi_x as f32 / 96.0).max(0.5)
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
                if ctx.display.dialog_open.load(Ordering::Relaxed) {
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
