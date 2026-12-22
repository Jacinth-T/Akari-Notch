use std::sync::Arc;

use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW, LoadImageW,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, IMAGE_ICON, LR_DEFAULTSIZE, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
};

use crate::app_ctx::{AppContext, AppEvent, WM_APP_TRAY};
use crate::platform::autostart;

const ID_OPEN: usize = 1;
const ID_SETTINGS: usize = 2;
const ID_FOCUS: usize = 3;
const ID_AUTOSTART: usize = 4;
const ID_QUIT: usize = 5;

const TRAY_UID: u32 = 1;

pub struct Tray {
    hwnd: HWND,
    focus_checked: bool,
    icon: HICON,
}

impl Tray {
    pub fn install(hwnd: HWND) -> Self {
        dark_menus();
        let icon = unsafe {
            let hmod = GetModuleHandleW(None).unwrap_or_default();
            // Load resource ID 1 embedded by build.rs; fallback to default app icon.
            LoadImageW(Some(hmod.into()), PCWSTR(1 as *const u16), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)
                .map(|h| HICON(h.0))
                .or_else(|_| LoadIconW(None, windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION))
                .unwrap_or_default()
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        let tip: Vec<u16> = "Akari Notch".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }

        Self {
            hwnd,
            focus_checked: false,
            icon,
        }
    }

    pub fn focus_checked(&self) -> bool {
        self.focus_checked
    }

    pub fn set_focus_checked(&mut self, on: bool) {
        self.focus_checked = on;
    }

    pub fn handle_message(&mut self, lparam: LPARAM, ctx: &Arc<AppContext>) {
        if let Some(next_focus) = handle_tray_message(self.hwnd, self.focus_checked, lparam, ctx) {
            self.focus_checked = next_focus;
        }
    }
}

/// Handles tray icon clicks without holding a WIN_STATE borrow across blocking TrackPopupMenu.
pub fn handle_tray_message(hwnd: HWND, focus_checked: bool, lparam: LPARAM, ctx: &Arc<AppContext>) -> Option<bool> {
    let msg = (lparam.0 & 0xFFFF) as u32;
    if msg == WM_LBUTTONUP {
        ctx.emit(AppEvent::Open(None));
        None
    } else if msg == WM_RBUTTONUP {
        show_menu(hwnd, focus_checked, ctx)
    } else {
        None
    }
}

fn show_menu(hwnd: HWND, focus_checked: bool, ctx: &Arc<AppContext>) -> Option<bool> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return None };
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, w!("Open Akari Notch\tCtrl+Alt+Space"));
        let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings \u{2026}"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let focus_flag = if focus_checked { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | focus_flag, ID_FOCUS, w!("Focus mode"));
        let auto_on = autostart::is_enabled();
        let auto_flag = if auto_on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | auto_flag, ID_AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit Akari Notch"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, windows::Win32::Foundation::WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        match cmd.0 as usize {
            ID_OPEN => ctx.emit(AppEvent::Open(None)),
            ID_SETTINGS => ctx.emit(AppEvent::Open(Some("settings".into()))),
            ID_FOCUS => {
                let next = !focus_checked;
                ctx.emit(AppEvent::FocusSet(next));
                return Some(next);
            }
            ID_AUTOSTART => {
                let next = !auto_on;
                if autostart::set_enabled(next).is_ok() {
                    ctx.emit(AppEvent::TrayAutostart(next));
                }
            }
            ID_QUIT => ctx.emit(AppEvent::TrayQuit),
            _ => {}
        }
        None
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// Dark tray menu matching the notch (`uxtheme.dll` ordinals 135 & 136).
fn dark_menus() {
    const FORCE_DARK: i32 = 2;
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(FORCE_DARK);
        }
        if let Some(f) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let flush_menu_themes: extern "system" fn() = std::mem::transmute(f);
            flush_menu_themes();
        }
        let _ = windows::Win32::Foundation::FreeLibrary(uxtheme);
    }
}
