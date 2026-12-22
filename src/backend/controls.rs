//! Overview: system volume and Windows focus.
//!
//! - Volume: default output device via `IAudioEndpointVolume` (same as the taskbar slider).
//! - Focus: Windows 11 focus session (`FocusSessionManager`, also turns on Do Not Disturb).
//!   Without that API (older builds), Do Not Disturb is set directly through the WNF state
//!   `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`, which is what the toggle in the
//!   notification center does.

use std::ffi::c_void;

use serde::Serialize;
use windows::UI::Shell::FocusSessionManager;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

#[derive(Clone, Debug, Serialize)]
pub struct Volume {
    /// 0..1
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Focus {
    pub active: bool,
    /// "focus" = focus session, "dnd" = only Do Not Disturb available
    pub kind: &'static str,
}

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        // Own thread per call (spawn_blocking) → MTA; "already initialized" is fine.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

fn read_volume() -> windows::core::Result<Volume> {
    let ep = endpoint()?;
    unsafe { Ok(Volume { level: ep.GetMasterVolumeLevelScalar()?, muted: ep.GetMute()?.as_bool() }) }
}

pub async fn volume_get() -> Result<Volume, String> {
    crate::perf::log_tid("CTRL volume_get start");
    let res = tokio::task::spawn_blocking(|| {
        let _sec = crate::perf::enter_section(crate::perf::SEC_VOLUME_GET);
        crate::perf::log_tid("CTRL volume_get blocking start");
        let r = read_volume().map_err(|e| e.message());
        crate::perf::log_tid("CTRL volume_get blocking end");
        r
    })
        .await
        .map_err(|e| e.to_string())?;
    crate::perf::log_tid("CTRL volume_get end");
    res
}

/// Sets `level` 0..1 and/or `muted`. Raising the volume unmutes, like Windows does.
pub async fn volume_set(level: Option<f32>, muted: Option<bool>) -> Result<Volume, String> {
    crate::perf::log_tid("CTRL volume_set start");
    let res = tokio::task::spawn_blocking(move || {
        let _sec = crate::perf::enter_section(crate::perf::SEC_VOLUME_SET);
        let ep = endpoint().map_err(|e| e.message())?;
        unsafe {
            if let Some(l) = level {
                ep.SetMasterVolumeLevelScalar(l.clamp(0.0, 1.0), std::ptr::null()).map_err(|e| e.message())?;
                if l > 0.0 && muted.is_none() {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
            if let Some(m) = muted {
                ep.SetMute(m, std::ptr::null()).map_err(|e| e.message())?;
            }
        }
        read_volume().map_err(|e| e.message())
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::perf::log_tid("CTRL volume_set end");
    res
}

// ── Focus / Do Not Disturb ────────────────────────────────────────────────────

const WNF_QUIET_HOURS: u64 = 0x0D83_063E_A3BF_1C75;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryWnfStateData(state: *const u64, type_id: *const c_void, scope: *const c_void, stamp: *mut u32, buffer: *mut c_void, size: *mut u32) -> i32;
    fn NtUpdateWnfStateData(state: *const u64, buffer: *const c_void, length: u32, type_id: *const c_void, scope: *const c_void, matching_stamp: u32, check_stamp: u32) -> i32;
}

/// 0 = off, 1 = priority only, 2 = alarms only.
fn dnd_profile() -> Option<u32> {
    let (mut stamp, mut value, mut size) = (0u32, 0u32, 4u32);
    let status = unsafe { NtQueryWnfStateData(&WNF_QUIET_HOURS, std::ptr::null(), std::ptr::null(), &mut stamp, (&mut value as *mut u32).cast(), &mut size) };
    (status >= 0).then_some(if size == 0 { 0 } else { value })
}

fn set_dnd(on: bool) -> Result<(), String> {
    let value: u32 = if on { 1 } else { 0 };
    let status = unsafe { NtUpdateWnfStateData(&WNF_QUIET_HOURS, (&value as *const u32).cast(), 4, std::ptr::null(), std::ptr::null(), 0, 0) };
    if status >= 0 { Ok(()) } else { Err(format!("Could not toggle Do Not Disturb ({status:#x})")) }
}

fn sessions() -> Option<FocusSessionManager> {
    FocusSessionManager::IsSupported().ok().filter(|&s| s).and_then(|_| FocusSessionManager::GetDefault().ok())
}

fn read_focus() -> Focus {
    let com_ok = unsafe {
        windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).is_ok()
    };
    let dnd = dnd_profile().is_some_and(|p| p != 0);
    let out = match sessions() {
        Some(m) => Focus { active: m.IsFocusActive().unwrap_or(false) || dnd, kind: "focus" },
        None => Focus { active: dnd, kind: "dnd" },
    };
    if com_ok {
        unsafe { windows::Win32::System::Com::CoUninitialize(); }
    }
    out
}

pub async fn focus_get() -> Focus {
    tokio::task::spawn_blocking(read_focus).await.unwrap_or(Focus { active: false, kind: "dnd" })
}

pub async fn focus_set(active: bool) -> Result<Focus, String> {
    tokio::task::spawn_blocking(move || {
        let com_ok = unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).is_ok()
        };
        let manager = sessions();
        let res = (|| -> Result<Focus, String> {
            if active {
                // Prefer a focus session; if that fails, at least Do Not Disturb.
                if manager.as_ref().and_then(|m| m.TryStartFocusSession().ok()).is_none() {
                    set_dnd(true)?;
                }
            } else {
                if let Some(m) = &manager {
                    let _ = m.DeactivateFocus();
                }
                if dnd_profile().is_some_and(|p| p != 0) {
                    set_dnd(false)?;
                }
            }
            Ok(read_focus())
        })();
        drop(manager);
        if com_ok {
            unsafe { windows::Win32::System::Com::CoUninitialize(); }
        }
        res
    })
    .await
    .map_err(|e| e.to_string())?
}
