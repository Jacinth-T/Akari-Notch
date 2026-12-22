//! Overview: system volume and Windows focus.
//!
//! - Volume: default output device via `IAudioEndpointVolume` (same as the taskbar slider).
//! - Focus: Windows 11 focus session (`FocusSessionManager`, also turns on Do Not Disturb).
//!   Without that API (older builds), Do Not Disturb is set directly through the WNF state
//!   `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`, which is what the toggle in the
//!   notification center does.

use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use serde::Serialize;
use crate::app_ctx::AppContext;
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

#[derive(Default)]
struct VolumeMailbox {
    pending_get: bool,
    pending_set: Option<(Option<f32>, Option<bool>)>,
    reply_ctx: Option<Arc<AppContext>>,
}

impl VolumeMailbox {
    fn queue_get(&mut self, ctx: Arc<AppContext>) {
        self.pending_get = true;
        self.reply_ctx = Some(ctx);
    }

    fn queue_set(&mut self, ctx: Arc<AppContext>, level: Option<f32>, muted: Option<bool>) {
        let entry = self.pending_set.get_or_insert((None, None));
        if let Some(l) = level {
            entry.0 = Some(l);
        }
        if let Some(m) = muted {
            entry.1 = Some(m);
        }
        self.reply_ctx = Some(ctx);
    }
}

type VolumeChannel = Arc<(Mutex<VolumeMailbox>, Condvar)>;

fn volume_worker() -> &'static VolumeChannel {
    static WORKER: OnceLock<VolumeChannel> = OnceLock::new();
    WORKER.get_or_init(|| {
        let ch: VolumeChannel = Arc::new((Mutex::new(VolumeMailbox::default()), Condvar::new()));
        let wch = Arc::clone(&ch);
        let _ = std::thread::Builder::new()
            .name("notch-volume".into())
            .spawn(move || run_volume_worker(wch));
        ch
    })
}

fn run_volume_worker(ch: VolumeChannel) {
    let _com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let (lock, cvar) = &*ch;
    loop {
        let (set_req, get_req, ctx) = {
            let mut mb = lock.lock().unwrap_or_else(|e| e.into_inner());
            while mb.pending_set.is_none() && !mb.pending_get {
                mb = match cvar.wait(mb) {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
            }
            let set_req = mb.pending_set.take();
            let get_req = if set_req.is_none() && mb.pending_get {
                mb.pending_get = false;
                true
            } else {
                false
            };
            let ctx = mb.reply_ctx.clone();
            (set_req, get_req, ctx)
        };
        if let Some((level, muted)) = set_req {
            let _sec = crate::perf::enter_section(crate::perf::SEC_VOLUME_SET);
            crate::perf::log_tid("CTRL volume_worker set start");
            let res = apply_volume_set(level, muted);
            crate::perf::log_tid("CTRL volume_worker set end");
            if let Some(ctx) = ctx {
                let vol = res.ok();
                ctx.dispatch(move |app| {
                    app.apply_volume_result(vol, true);
                });
            }
            continue;
        }
        if get_req {
            let _sec = crate::perf::enter_section(crate::perf::SEC_VOLUME_GET);
            crate::perf::log_tid("CTRL volume_worker get start");
            let vol = read_volume().ok();
            crate::perf::log_tid("CTRL volume_worker get end");
            if let Some(ctx) = ctx {
                ctx.dispatch(move |app| {
                    app.apply_volume_result(vol, false);
                });
            }
        }
    }
}

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

fn read_volume() -> windows::core::Result<Volume> {
    let ep = endpoint()?;
    unsafe { Ok(Volume { level: ep.GetMasterVolumeLevelScalar()?, muted: ep.GetMute()?.as_bool() }) }
}

fn apply_volume_set(level: Option<f32>, muted: Option<bool>) -> Result<Volume, String> {
    let ep = endpoint().map_err(|e| e.message())?;
    unsafe {
        if let Some(l) = level {
            ep.SetMasterVolumeLevelScalar(l.clamp(0.0, 1.0), std::ptr::null())
                .map_err(|e| e.message())?;
            if l > 0.0 && muted.is_none() {
                let _ = ep.SetMute(false, std::ptr::null());
            }
        }
        if let Some(m) = muted {
            ep.SetMute(m, std::ptr::null()).map_err(|e| e.message())?;
        }
    }
    read_volume().map_err(|e| e.message())
}

/// Non-blocking, coalesced volume read on the dedicated `notch-volume` MTA thread.
pub fn request_volume_get(ctx: &Arc<AppContext>) {
    let (lock, cvar) = &**volume_worker();
    let mut mb = lock.lock().unwrap_or_else(|e| e.into_inner());
    mb.queue_get(Arc::clone(ctx));
    drop(mb);
    cvar.notify_one();
}

/// Non-blocking, coalesced volume write on the dedicated `notch-volume` MTA thread.
pub fn request_volume_set(ctx: &Arc<AppContext>, level: Option<f32>, muted: Option<bool>) {
    let (lock, cvar) = &**volume_worker();
    let mut mb = lock.lock().unwrap_or_else(|e| e.into_inner());
    mb.queue_set(Arc::clone(ctx), level, muted);
    drop(mb);
    cvar.notify_one();
}

pub async fn volume_get() -> Result<Volume, String> {
    crate::perf::log_tid("CTRL volume_get start");
    let res = tokio::task::spawn_blocking(|| {
        let _sec = crate::perf::enter_section(crate::perf::SEC_VOLUME_GET);
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        read_volume().map_err(|e| e.message())
    })
        .await
        .map_err(|e| e.to_string())?;
    crate::perf::log_tid("CTRL volume_get end");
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

#[cfg(test)]
mod tests {
    use super::VolumeMailbox;

    #[test]
    fn volume_mailbox_coalesces_latest_level_and_mute() {
        let mut mb = VolumeMailbox::default();
        let entry = mb.pending_set.get_or_insert((None, None));
        entry.0 = Some(0.2);
        let entry = mb.pending_set.get_or_insert((None, None));
        entry.1 = Some(true);
        let entry = mb.pending_set.get_or_insert((None, None));
        entry.0 = Some(0.8);
        assert_eq!(mb.pending_set, Some((Some(0.8), Some(true))));
    }
}
