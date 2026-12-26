use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use windows::core::{w, Interface, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, IPersistFile, STGM,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItemImageFactory, IShellLinkW, ShellExecuteExW,
    ShellExecuteW, ShellLink, SHCreateItemFromParsingName, SHGetFileInfoW, FOS_FILEMUSTEXIST,
    FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST, SEE_MASK_FLAG_NO_UI,
    SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SIGDN_FILESYSPATH,
    SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, SW_SHOWNORMAL,
};

use crate::display::DisplayState;
use crate::hit_test::HitState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub target_path: String,
    pub lnk_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickedApp {
    pub id: String,
    pub name: String,
    pub target_path: String,
    pub lnk_path: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedIcon {
    pub mtime: u64,
    pub data_url: String,
}

#[derive(Default)]
pub struct AppsState {
    pub apps: Mutex<Vec<AppEntry>>,
    pub added: Mutex<Vec<AppEntry>>,
    pub loaded: AtomicBool,
    pub icon_cache: Mutex<HashMap<String, CachedIcon>>,
}

/// Normalizes a filesystem path for stable ID generation and availability checks.
fn normalize_path(path: &str) -> String {
    let canonical = std::fs::canonicalize(path)
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    canonical
        .trim()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_lowercase()
}

/// Looks up an app entry across both Start Menu indexed apps and user-added apps.
fn find_app_entry(state: &AppsState, id: &str) -> Option<AppEntry> {
    if let Some(entry) = state.apps.lock().unwrap().iter().find(|a| a.id == id).cloned() {
        return Some(entry);
    }
    state.added.lock().unwrap().iter().find(|a| a.id == id).cloned()
}

/// Checks whether a user-added app's file (and resolved target, if different) still exists on disk.
fn is_added_entry_available(entry: &AppEntry) -> bool {
    if !Path::new(&entry.lnk_path).is_file() {
        return false;
    }
    if !entry.target_path.is_empty()
        && normalize_path(&entry.target_path) != normalize_path(&entry.lnk_path)
    {
        return Path::new(&entry.target_path).exists();
    }
    true
}

/// Generates a deterministic 16-character hex ID from the shortcut path.
fn app_id(path: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    format!("{:x}", hasher.finalize())[..16].to_string()
}

/// Tests whether a shortcut name should be skipped.
fn should_skip_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let lower = lower.trim();

    // Check uninstallers
    if lower.contains("uninstall")
        || lower.contains("deinstallier")
        || lower.contains("entfernen")
        || lower.contains("remove")
    {
        return true;
    }

    // Check documentation, help, web links, release notes
    if lower.contains("readme")
        || lower.contains("liesmich")
        || lower.contains("help")
        || lower.contains("hilfe")
        || lower.contains("documentation")
        || lower.contains("dokumentation")
        || lower.contains("docs")
        || lower.contains("manual")
        || lower.contains("handbuch")
        || lower.contains("release notes")
        || lower.contains("changelog")
        || lower.contains("license")
        || lower.contains("lizenz")
        || lower.contains("website")
        || lower.contains("webseite")
        || lower.contains("official site")
        || lower.starts_with("==")
        || lower.ends_with(".url")
    {
        return true;
    }

    false
}

/// Tests whether a resolved target path indicates an uninstaller or documentation file.
fn should_skip_target(target: &str) -> bool {
    let lower = target.to_lowercase();
    let lower = lower.trim();

    if lower.ends_with(".url")
        || lower.ends_with(".html")
        || lower.ends_with(".htm")
        || lower.ends_with(".txt")
        || lower.ends_with(".pdf")
        || lower.ends_with(".chm")
        || lower.ends_with("unins000.exe")
        || lower.ends_with("uninstall.exe")
    {
        return true;
    }

    false
}

/// Recursively collect all `.lnk` files in a directory.
fn collect_lnks(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_lnks(&path, out);
            } else if path.is_file() {
                if let Some(ext) = path.extension() {
                    if ext.eq_ignore_ascii_case("lnk") {
                        out.push(path);
                    }
                }
            }
        }
    }
}

/// Resolves the target executable/file path from a `.lnk` file using IShellLinkW.
fn resolve_lnk_target(link: &IShellLinkW, persist: &IPersistFile, lnk_path: &Path) -> Option<String> {
    let wide: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        if persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).is_err() {
            return None;
        }

        let mut buf = [0u16; 512];
        if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let target = String::from_utf16_lossy(&buf[..len]);
        if target.is_empty() {
            None
        } else {
            Some(target)
        }
    }
}

/// Performs a full scan of the user and common Start Menu Programs directories.
pub fn scan_start_menu() -> Vec<AppEntry> {
    let start_time = Instant::now();
    let mut lnk_files = Vec::new();

    // 1. User Start Menu
    if let Ok(appdata) = std::env::var("APPDATA") {
        let user_dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs");
        collect_lnks(&user_dir, &mut lnk_files);
    }

    // 2. All Users / System Start Menu
    if let Ok(programdata) = std::env::var("ProgramData") {
        let common_dir = PathBuf::from(programdata).join(r"Microsoft\Windows\Start Menu\Programs");
        collect_lnks(&common_dir, &mut lnk_files);
    }

    // Initialize COM on this worker thread
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let shell_link: Option<(IShellLinkW, IPersistFile)> = unsafe {
        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .ok()
            .and_then(|link: IShellLinkW| {
                let persist: IPersistFile = link.cast().ok()?;
                Some((link, persist))
            })
    };

    let mut apps = Vec::new();
    let mut seen_names = HashSet::new();

    for lnk in lnk_files {
        let name = match lnk.file_stem() {
            Some(stem) => stem.to_string_lossy().to_string(),
            None => continue,
        };

        if should_skip_name(&name) {
            continue;
        }

        let target_path = shell_link
            .as_ref()
            .and_then(|(link, persist)| resolve_lnk_target(link, persist, &lnk))
            .unwrap_or_default();

        if !target_path.is_empty() && should_skip_target(&target_path) {
            continue;
        }

        let normalized = name.to_lowercase();
        if !seen_names.insert(normalized) {
            // Duplicate app name, skip
            continue;
        }

        let lnk_str = lnk.to_string_lossy().to_string();
        let id = app_id(&lnk_str);

        apps.push(AppEntry {
            id,
            name,
            target_path,
            lnk_path: lnk_str,
        });
    }

    drop(shell_link);
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }

    // Sort apps alphabetically by name (case-insensitive)
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let elapsed = start_time.elapsed();
    eprintln!(
        "[apps] Scanned {} apps in {} ms",
        apps.len(),
        elapsed.as_millis()
    );

    apps
}

/// Spawns the initial background scan at app startup.
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let scanned = scan_start_menu();
        if let Some(state) = app.try_state::<AppsState>() {
            *state.apps.lock().unwrap() = scanned;
            state.loaded.store(true, Ordering::Release);
        }
    });
}

/// Returns the cached list of apps. If not loaded yet, performs an immediate scan.
#[tauri::command]
pub fn list_apps(state: State<'_, AppsState>) -> Vec<AppEntry> {
    let list = state.apps.lock().unwrap().clone();
    if list.is_empty() && !state.loaded.load(Ordering::Acquire) {
        let scanned = scan_start_menu();
        *state.apps.lock().unwrap() = scanned.clone();
        state.loaded.store(true, Ordering::Release);
        scanned
    } else {
        list
    }
}

/// Runs STA Shell COM work on a dedicated OS thread instead of Tokio's shared blocking pool,
/// avoiding `RPC_E_CHANGED_MODE` if a pool thread was previously initialized as MTA.
async fn run_sta<T, F>(name: &'static str, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())
}

/// Refreshes the cache by rescanning the Start Menu in the background and returns the new list.
#[tauri::command]
pub async fn refresh_apps(app: AppHandle) -> Result<Vec<AppEntry>, String> {
    run_sta("notch-apps-scan", move || {
        let scanned = scan_start_menu();
        if let Some(state) = app.try_state::<AppsState>() {
            *state.apps.lock().unwrap() = scanned.clone();
            state.loaded.store(true, Ordering::Release);
        }
        scanned
    })
    .await
}

/// Executes a .lnk shortcut, .exe, or URL using ShellExecute.
pub fn launch_lnk(lnk_path: &str) -> Result<(), String> {
    let wide_path: Vec<u16> = lnk_path.encode_utf16().chain(Some(0)).collect();
    let ret = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(wide_path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };

    let code = ret.0 as isize;
    if code <= 32 {
        Err(format!("ShellExecute error code {}", code))
    } else {
        Ok(())
    }
}

/// Launches a Launchpad target (`.exe`, `.lnk`, or `http://`/`https://` URL).
#[tauri::command]
pub fn launch_target(target: String, kind: String) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("missing".to_string());
    }

    match kind.as_str() {
        "exe" | "lnk" => {
            let p = Path::new(trimmed);
            if !p.is_file() {
                return Err("missing".to_string());
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "exe" && ext != "lnk" {
                return Err("unsupported".to_string());
            }
            launch_lnk(trimmed).map_err(|e| format!("Failed to launch '{}': {}", trimmed, e))
        }
        "url" => {
            let lower = trimmed.to_ascii_lowercase();
            let rest = if let Some(r) = lower.strip_prefix("https://") {
                r
            } else if let Some(r) = lower.strip_prefix("http://") {
                r
            } else {
                return Err("invalid_url".to_string());
            };
            if rest.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err("invalid_url".to_string());
            }
            launch_lnk(trimmed).map_err(|e| format!("Failed to open '{}': {}", trimmed, e))
        }
        _ => Err("unsupported".to_string()),
    }
}

/// Launches an existing `.exe` or `.lnk` target elevated via `ShellExecuteExW` (`"runas"`).
/// Returns `Ok(true)` if launched, `Ok(false)` if the user cancelled UAC (`ERROR_CANCELLED`).
#[tauri::command]
pub async fn launch_target_admin(
    target: String,
    kind: String,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<bool, String> {
    let trimmed = target.trim().to_string();
    if trimmed.is_empty() {
        return Err("missing".to_string());
    }
    if kind != "exe" && kind != "lnk" {
        return Err("unsupported".to_string());
    }
    let p = Path::new(&trimmed);
    if !p.is_file() {
        return Err("missing".to_string());
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "exe" && ext != "lnk" {
        return Err("unsupported".to_string());
    }

    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(true);
    }
    let _ = window.set_always_on_top(false);
    let own_hwnd = window.hwnd().ok().map(|h| h.0 as isize);

    let res = run_sta("notch-runas", move || {
        let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let wide_path: Vec<u16> = trimmed.encode_utf16().chain(Some(0)).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI,
            hwnd: own_hwnd.map(|h| HWND(h as *mut _)).unwrap_or_default(),
            lpVerb: w!("runas"),
            lpFile: PCWSTR(wide_path.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let exec_res = unsafe { ShellExecuteExW(&mut info) };
        if com_initialized {
            unsafe {
                CoUninitialize();
            }
        }
        match exec_res {
            Ok(()) => Ok(true),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
            Err(e) => Err(format!("Failed to launch '{}' as administrator: {}", trimmed, e)),
        }
    })
    .await?;

    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(false);
    }
    let _ = window.set_always_on_top(true);
    if !matches!(res, Ok(true)) {
        let _ = window.set_focus();
    }
    if let Some(hit) = app.try_state::<HitState>() {
        hit.refresh();
    }

    res
}

/// Validates whether a typed Launchpad target path points to an existing `.exe` or `.lnk` file.
#[tauri::command]
pub fn check_launchpad_target(path: String) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    if !p.is_file() {
        return false;
    }
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
}

/// Launches the app associated with the given ID using ShellExecute on its .lnk or .exe file.
#[tauri::command]
pub fn launch_app(id: String, state: State<'_, AppsState>) -> Result<(), String> {
    let entry = find_app_entry(&state, &id)
        .ok_or_else(|| format!("App with ID '{}' not found", id))?;
    if !Path::new(&entry.lnk_path).is_file() {
        return Err("missing".to_string());
    }
    launch_lnk(&entry.lnk_path).map_err(|e| format!("Failed to launch '{}': {}", entry.name, e))
}

/// Syncs persisted user-added apps into backend state so launch and icon commands reuse the same code path.
/// Returns IDs of user-added apps whose files are currently missing on disk.
#[tauri::command]
pub fn sync_added_apps(apps: Vec<AppEntry>, state: State<'_, AppsState>) -> Vec<String> {
    let unavailable = apps
        .iter()
        .filter(|a| !is_added_entry_available(a))
        .map(|a| a.id.clone())
        .collect();
    *state.added.lock().unwrap() = apps;
    unavailable
}

/// Re-checks disk availability for synced user-added apps.
#[tauri::command]
pub fn check_added_apps(state: State<'_, AppsState>) -> Vec<String> {
    state
        .added
        .lock()
        .unwrap()
        .iter()
        .filter(|a| !is_added_entry_available(a))
        .map(|a| a.id.clone())
        .collect()
}

/// Inspects a chosen `.exe` or `.lnk` file and builds a `PickedApp` descriptor.
fn inspect_picked_file(path_str: &str) -> Result<PickedApp, String> {
    let path = Path::new(path_str);
    if !path.is_file() {
        return Err("missing".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "exe" && ext != "lnk" {
        return Err("unsupported".to_string());
    }

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "unsupported".to_string())?;

    let target_path = if ext == "lnk" {
        let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let resolved = unsafe {
            CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .ok()
                .and_then(|link| {
                    let persist: IPersistFile = link.cast().ok()?;
                    resolve_lnk_target(&link, &persist, path)
                })
        }
        .unwrap_or_default();
        if com_initialized {
            unsafe {
                CoUninitialize();
            }
        }
        if !resolved.is_empty() && !Path::new(&resolved).exists() {
            return Err("missing".to_string());
        }
        resolved
    } else {
        path_str.to_string()
    };

    let id = app_id(&format!("user:{}", normalize_path(path_str)));
    Ok(PickedApp {
        id,
        name,
        target_path,
        lnk_path: path_str.to_string(),
        kind: ext,
    })
}

/// Opens the native Windows file picker filtered to `.exe` and `.lnk` without dereferencing shortcuts.
fn open_app_file_dialog(own_hwnd: Option<isize>) -> Result<Option<PickedApp>, String> {
    const ERROR_CANCELLED_HR: HRESULT = HRESULT::from_win32(1223);
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

    let chosen: Result<Option<String>, String> = (|| {
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| e.to_string())?;

        unsafe {
            let mut opts = dialog.GetOptions().map_err(|e| e.to_string())?;
            opts |= FOS_FILEMUSTEXIST
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_NODEREFERENCELINKS;
            dialog.SetOptions(opts).map_err(|e| e.to_string())?;

            let filters = [
                COMDLG_FILTERSPEC {
                    pszName: w!("Apps (*.exe; *.lnk)"),
                    pszSpec: w!("*.exe;*.lnk"),
                },
                COMDLG_FILTERSPEC {
                    pszName: w!("Programs (*.exe)"),
                    pszSpec: w!("*.exe"),
                },
                COMDLG_FILTERSPEC {
                    pszName: w!("Shortcuts (*.lnk)"),
                    pszSpec: w!("*.lnk"),
                },
            ];
            dialog.SetFileTypes(&filters).map_err(|e| e.to_string())?;
            dialog.SetFileTypeIndex(1).map_err(|e| e.to_string())?;

            let owner = own_hwnd.map(|h| HWND(h as *mut _));
            if let Err(err) = dialog.Show(owner) {
                if err.code() == ERROR_CANCELLED_HR {
                    return Ok(None);
                }
                return Err(err.to_string());
            }

            let item = dialog.GetResult().map_err(|e| e.to_string())?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
            let path_str = pwstr.to_string().map_err(|e| e.to_string());
            CoTaskMemFree(Some(pwstr.0.cast()));
            Ok(Some(path_str?))
        }
    })();

    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }

    match chosen? {
        Some(path_str) => inspect_picked_file(&path_str).map(Some),
        None => Ok(None),
    }
}

/// Opens a native file picker for adding a portable `.exe` or `.lnk` app.
/// Temporarily suspends the notch's always-on-top polling so the dialog never opens behind it.
#[tauri::command]
pub async fn pick_app_file(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<PickedApp>, String> {
    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(true);
    }
    let _ = window.set_always_on_top(false);
    let own_hwnd = window.hwnd().ok().map(|h| h.0 as isize);

    let res = run_sta("notch-dialog", move || open_app_file_dialog(own_hwnd)).await?;

    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(false);
    }
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    if let Some(hit) = app.try_state::<HitState>() {
        hit.refresh();
    }

    res
}

/// Runs a modal native dialog on a blocking thread while keeping the notch behind it and restoring focus afterwards.
pub(crate) async fn run_native_dialog<T, F>(
    app: &AppHandle,
    window: &WebviewWindow,
    f: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(Option<isize>) -> Result<T, String> + Send + 'static,
{
    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(true);
    }
    let _ = window.set_always_on_top(false);
    let own_hwnd = window.hwnd().ok().map(|h| h.0 as isize);

    let res = run_sta("notch-dialog", move || f(own_hwnd)).await?;

    if let Some(display) = app.try_state::<DisplayState>() {
        display.set_dialog_open(false);
    }
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    if let Some(hit) = app.try_state::<HitState>() {
        hit.refresh();
    }

    res
}

/// Opens the native file picker for Launchpad (`.exe` / `.lnk`) without modifying `AppsState.added`.
#[tauri::command]
pub async fn pick_launchpad_target(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<PickedApp>, String> {
    run_native_dialog(&app, &window, open_app_file_dialog).await
}

/// Opens a native image picker (`png`, `jpg`, `jpeg`, `webp`, `ico`, `bmp`, `gif`),
/// decodes and resizes to 128x128, and returns a PNG data URL.
fn open_icon_file_dialog(own_hwnd: Option<isize>) -> Result<Option<String>, String> {
    const ERROR_CANCELLED_HR: HRESULT = HRESULT::from_win32(1223);
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

    let chosen: Result<Option<String>, String> = (|| {
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| e.to_string())?;

        unsafe {
            let mut opts = dialog.GetOptions().map_err(|e| e.to_string())?;
            opts |= FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
            dialog.SetOptions(opts).map_err(|e| e.to_string())?;

            let filters = [COMDLG_FILTERSPEC {
                pszName: w!("Images (*.png; *.jpg; *.jpeg; *.webp; *.ico; *.bmp; *.gif)"),
                pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.ico;*.bmp;*.gif"),
            }];
            dialog.SetFileTypes(&filters).map_err(|e| e.to_string())?;
            dialog.SetFileTypeIndex(1).map_err(|e| e.to_string())?;

            let owner = own_hwnd.map(|h| HWND(h as *mut _));
            if let Err(err) = dialog.Show(owner) {
                if err.code() == ERROR_CANCELLED_HR {
                    return Ok(None);
                }
                return Err(err.to_string());
            }

            let item = dialog.GetResult().map_err(|e| e.to_string())?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
            let path_str = pwstr.to_string().map_err(|e| e.to_string());
            CoTaskMemFree(Some(pwstr.0.cast()));
            Ok(Some(path_str?))
        }
    })();

    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }

    let Some(path_str) = chosen? else {
        return Ok(None);
    };

    let path = Path::new(&path_str);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "ico" | "bmp" | "gif"
    ) {
        return Err("unsupported".to_string());
    }

    const MAX_ICON_FILE_BYTES: u64 = 50 * 1024 * 1024;
    if std::fs::metadata(path).ok().is_none_or(|m| m.len() > MAX_ICON_FILE_BYTES) {
        return Err("invalid_image".to_string());
    }
    let img = image::open(path).map_err(|_| "invalid_image".to_string())?;
    let resized = img.resize(128, 128, image::imageops::FilterType::Lanczos3);
    let mut png = Vec::new();
    resized
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|_| "invalid_image".to_string())?;

    Ok(Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    )))
}

/// Opens a native image picker for a Launchpad entry icon.
#[tauri::command]
pub async fn pick_launchpad_icon(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<String>, String> {
    run_native_dialog(&app, &window, open_icon_file_dialog).await
}

/// Returns the modification time of a `.lnk` file in seconds since UNIX epoch.
fn get_lnk_mtime(path: &str) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const MAX_DISK_CACHE_FILES: usize = 300;
const PRUNE_TARGET_FILES: usize = 200;

/// Prunes older cache files for the same app ID and ensures total cached files don't exceed the limit.
fn clean_disk_cache(cache_dir: &Path, current_id: &str, current_file: &str) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else { return };
    let mut files = Vec::new();
    let prefix = format!("{}_", current_id);

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                // Delete older version of the same app icon
                if name.starts_with(&prefix) && name != current_file {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    let mtime = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    files.push((path, mtime));
                }
            }
        }
    }

    if files.len() > MAX_DISK_CACHE_FILES {
        files.sort_by_key(|(_, mtime)| *mtime);
        let to_remove = files.len().saturating_sub(PRUNE_TARGET_FILES);
        for (path, _) in files.into_iter().take(to_remove) {
            let _ = std::fs::remove_file(path);
        }
    }
}

const MAX_ICON_DIM: i32 = 4096;

fn checked_bitmap_buf_len(w: i32, h: i32) -> Option<(i32, i32, usize)> {
    let h = h.checked_abs()?;
    if w <= 0 || h <= 0 || w > MAX_ICON_DIM || h > MAX_ICON_DIM {
        return None;
    }
    let len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    Some((w, h, len))
}

/// Converts a Win32 HBITMAP to an RgbaImage, handling alpha premultiplication.
unsafe fn hbitmap_to_rgba(hbitmap: HBITMAP) -> Option<image::RgbaImage> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbitmap.into(),
        std::mem::size_of::<BITMAP>() as i32,
        Some((&mut bm as *mut BITMAP).cast()),
    ) == 0
    {
        return None;
    }
    let (w, h, buf_len) = checked_bitmap_buf_len(bm.bmWidth, bm.bmHeight)?;
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h, // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut px = vec![0u8; buf_len];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(
        dc,
        hbitmap,
        0,
        h as u32,
        Some(px.as_mut_ptr().cast()),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(dc);
    if lines == 0 {
        return None;
    }

    let has_alpha = px.chunks(4).any(|p| p[3] > 0);
    for p in px.chunks_mut(4) {
        p.swap(0, 2); // BGRA -> RGBA
        if !has_alpha {
            p[3] = 255;
        } else {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                p[0] = ((p[0] as u32 * 255) / a).min(255) as u8;
                p[1] = ((p[1] as u32 * 255) / a).min(255) as u8;
                p[2] = ((p[2] as u32 * 255) / a).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, px)
}

/// Encodes an RgbaImage to PNG bytes, downscaling oversized images (> max_px) to max_px x max_px.
/// Smaller images are returned unscaled.
fn encode_rgba_to_png_max(img: image::RgbaImage, max_px: u32) -> Option<Vec<u8>> {
    let final_img = if img.width() > max_px || img.height() > max_px {
        image::imageops::resize(&img, max_px, max_px, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut png = Vec::new();
    final_img
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// Encodes an RgbaImage to PNG bytes, downscaling oversized images (> 64px) to 64x64.
fn encode_rgba_to_png(img: image::RgbaImage) -> Option<Vec<u8>> {
    // 32x32 shown; extract at 64 and downscale for crisp high-DPI (125% scaling).
    encode_rgba_to_png_max(img, 64)
}

/// Extracts an icon using IShellItemImageFactory at `size_px` (caps to `size_px`, never upscales smaller icons).
fn extract_shell_item_icon_size(path: &str, size_px: i32) -> Option<Vec<u8>> {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let size = SIZE {
            cx: size_px,
            cy: size_px,
        };
        let hbitmap = factory
            .GetImage(size, SIIGBF_ICONONLY)
            .or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT))
            .ok()?;
        let img = hbitmap_to_rgba(hbitmap);
        let _ = DeleteObject(hbitmap.into());
        let img = img?;
        encode_rgba_to_png_max(img, size_px as u32)
    }
}

/// Extracts an icon using IShellItemImageFactory (preferred, avoids shortcut arrow overlay).
fn extract_shell_item_icon(path: &str) -> Option<Vec<u8>> {
    extract_shell_item_icon_size(path, 64)
}

/// Extracts a 128 px PNG data URL for any `.exe` or `.lnk` path using the shell image factory
/// (returning smaller icons unscaled if only a smaller icon is available).
#[tauri::command]
pub async fn get_path_icon(path: String) -> Result<Option<String>, String> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let p = Path::new(&trimmed);
    if !p.is_file() {
        return Ok(None);
    }
    let is_supported = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false);
    if !is_supported {
        return Ok(None);
    }

    run_sta("notch-lp-icon", move || {
        let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

        let mut png_bytes = extract_shell_item_icon_size(&trimmed, 128);
        if png_bytes.is_none()
            && Path::new(&trimmed)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            if let Some(target) = unsafe {
                CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
                    .ok()
                    .and_then(|link| {
                        let persist: IPersistFile = link.cast().ok()?;
                        resolve_lnk_target(&link, &persist, Path::new(&trimmed))
                    })
            } {
                if !target.is_empty() {
                    png_bytes = extract_shell_item_icon_size(&target, 128);
                }
            }
        }

        if com_initialized {
            unsafe {
                CoUninitialize();
            }
        }

        png_bytes.map(|bytes| {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            )
        })
    })
    .await
}

/// Converts a Win32 HICON to PNG bytes.
unsafe fn hicon_to_png(hicon: HICON) -> Option<Vec<u8>> {
    let mut ii = ICONINFO::default();
    GetIconInfo(hicon, &mut ii).ok()?;
    let result = (|| {
        let mut bm = BITMAP::default();
        if GetObjectW(
            ii.hbmColor.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        ) == 0
        {
            return None;
        }
        let (w, h, buf_len) = checked_bitmap_buf_len(bm.bmWidth, bm.bmHeight)?;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut px = vec![0u8; buf_len];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            ii.hbmColor,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        let has_alpha = px.chunks(4).any(|p| p[3] > 0);
        for p in px.chunks_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            }
        }
        let img = image::RgbaImage::from_raw(w as u32, h as u32, px)?;
        encode_rgba_to_png(img)
    })();
    if !ii.hbmColor.is_invalid() {
        let _ = DeleteObject(ii.hbmColor.into());
    }
    if !ii.hbmMask.is_invalid() {
        let _ = DeleteObject(ii.hbmMask.into());
    }
    result
}

/// Fallback icon extraction using SHGetFileInfoW.
fn extract_file_info_icon(path: &str) -> Option<Vec<u8>> {
    if !Path::new(path).is_file() {
        return None;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let png = hicon_to_png(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        png
    }
}

/// Extracts an icon from a shortcut (.lnk) or its target executable.
pub fn extract_icon(lnk_path: &str, target_path: &str) -> Option<Vec<u8>> {
    // 1. Preferred: IShellItemImageFactory on .lnk path (avoids shortcut arrow overlay)
    if let Some(png) = extract_shell_item_icon(lnk_path) {
        return Some(png);
    }
    // 2. IShellItemImageFactory on target path if available
    if !target_path.is_empty() {
        if let Some(png) = extract_shell_item_icon(target_path) {
            return Some(png);
        }
    }
    // 3. Fallback: SHGetFileInfoW on .lnk path
    if let Some(png) = extract_file_info_icon(lnk_path) {
        return Some(png);
    }
    // 4. Fallback: SHGetFileInfoW on target path
    if !target_path.is_empty() {
        if let Some(png) = extract_file_info_icon(target_path) {
            return Some(png);
        }
    }
    None
}

/// Retrieves an app's icon as a PNG data URL.
/// Cached in memory and on disk keyed by app id and .lnk modified time.
/// Extracts lazily on a background thread via spawn_blocking.
#[tauri::command]
pub async fn get_app_icon(
    id: String,
    app: AppHandle,
    state: State<'_, AppsState>,
) -> Result<Option<String>, String> {
    // 1. Fast path: check in-memory cache
    let Some(entry) = find_app_entry(&state, &id) else {
        return Ok(None);
    };

    let mtime = get_lnk_mtime(&entry.lnk_path);
    if let Some(cached) = state.icon_cache.lock().unwrap().get(&id) {
        if cached.mtime == mtime {
            return Ok(Some(cached.data_url.clone()));
        }
    }

    // 2. Background worker: check disk cache and extract if needed
    let app_handle = app.clone();
    run_sta("notch-app-icon", move || {
        // Double-check memory cache in case another task populated it
        if let Some(app_state) = app_handle.try_state::<AppsState>() {
            if let Some(cached) = app_state.icon_cache.lock().unwrap().get(&id) {
                if cached.mtime == mtime {
                    return Some(cached.data_url.clone());
                }
            }
        }

        let cache_dir = app_handle
            .path()
            .app_data_dir()
            .ok()
            .map(|d| d.join("app_icons"));

        let file_name = format!("{}_{}.png", id, mtime);

        // Check disk cache
        if let Some(ref dir) = cache_dir {
            let disk_path = dir.join(&file_name);
            if disk_path.is_file() {
                if let Ok(png_bytes) = std::fs::read(&disk_path) {
                    let data_url = format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&png_bytes)
                    );
                    if let Some(app_state) = app_handle.try_state::<AppsState>() {
                        app_state.icon_cache.lock().unwrap().insert(
                            id.clone(),
                            CachedIcon {
                                mtime,
                                data_url: data_url.clone(),
                            },
                        );
                    }
                    return Some(data_url);
                }
            }
        }

        // Initialize COM on this worker thread
        let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

        let png_bytes = extract_icon(&entry.lnk_path, &entry.target_path);

        if com_initialized {
            unsafe {
                CoUninitialize();
            }
        }

        let png_bytes = png_bytes?;

        // Save to disk cache
        if let Some(ref dir) = cache_dir {
            let _ = std::fs::create_dir_all(dir);
            let disk_path = dir.join(&file_name);
            let _ = std::fs::write(&disk_path, &png_bytes);
            clean_disk_cache(dir, &id, &file_name);
        }

        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png_bytes)
        );

        if let Some(app_state) = app_handle.try_state::<AppsState>() {
            app_state.icon_cache.lock().unwrap().insert(
                id,
                CachedIcon {
                    mtime,
                    data_url: data_url.clone(),
                },
            );
        }

        Some(data_url)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan() {
        let start = Instant::now();
        let apps = scan_start_menu();
        let elapsed = start.elapsed();
        println!("\n=== Apps Scan Result ===");
        println!("Found {} apps in {} ms", apps.len(), elapsed.as_millis());
        for app in &apps {
            println!("  [{}] {} -> target: '{}' (lnk: '{}')", app.id, app.name, app.target_path, app.lnk_path);
        }
        assert!(!apps.is_empty(), "Should find at least some apps");
    }

    #[test]
    fn test_launch_nonexistent() {
        let res = launch_lnk(r"C:\nonexistent_path_test_12345.lnk");
        assert!(res.is_err(), "Non-existent shortcut should return an error");
    }

    #[test]
    fn test_extract_icon() {
        let apps = scan_start_menu();
        assert!(!apps.is_empty(), "Should find apps to test icon extraction");

        let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

        // 1. Time to first icon (cold)
        let first_app = &apps[0];
        let t0 = Instant::now();
        let png = extract_icon(&first_app.lnk_path, &first_app.target_path);
        let time_first_icon = t0.elapsed();
        assert!(png.is_some(), "First app icon should be extracted");
        let bytes = png.unwrap();
        // Check PNG signature: 0x89 'P' 'N' 'G' 0x0D 0x0A 0x1A 0x0A
        assert_eq!(&bytes[..4], &[0x89, 0x50, 0x4E, 0x47], "Icon must be a valid PNG");

        // 2. Measure 8 icons cold
        let sample_count = apps.len().min(8);
        let t_cold = Instant::now();
        let mut extracted_icons = Vec::new();
        let mut failed_apps = Vec::new();
        for app in apps.iter().take(sample_count) {
            match extract_icon(&app.lnk_path, &app.target_path) {
                Some(data) => extracted_icons.push((app.name.clone(), data)),
                None => failed_apps.push(app.name.clone()),
            }
        }
        let time_8_cold = t_cold.elapsed();

        // 3. Measure warm (using in-memory HashMap cache)
        let mut cache: HashMap<String, Vec<u8>> = HashMap::new();
        for (name, data) in &extracted_icons {
            cache.insert(name.clone(), data.clone());
        }

        let t_warm = Instant::now();
        for app in apps.iter().take(sample_count) {
            let _ = cache.get(&app.name);
        }
        let time_8_warm = t_warm.elapsed();

        if com_ok {
            unsafe {
                CoUninitialize();
            }
        }

        // 4. Test all apps on the system to report fallbacks
        let mut all_failed = Vec::new();
        for app in &apps {
            if extract_icon(&app.lnk_path, &app.target_path).is_none() {
                all_failed.push(app.name.clone());
            }
        }

        println!("\n=== Icon Extraction Benchmark ===");
        println!("Time to first icon (cold): {:.2?}", time_first_icon);
        println!("Time for {} icons (cold): {:.2?}", sample_count, time_8_cold);
        println!("Time for {} icons (warm): {:.2?}", sample_count, time_8_warm);
        println!("Extracted sample: {} / {}", extracted_icons.len(), sample_count);
        println!("All apps tested: {} total, {} succeeded, {} failed (letter tile fallback)", apps.len(), apps.len() - all_failed.len(), all_failed.len());
        if !all_failed.is_empty() {
            println!("Apps falling back to letter tile: {:?}", all_failed);
        } else {
            println!("Apps falling back to letter tile: None (all {} apps have valid icons)", apps.len());
        }

        assert!(!extracted_icons.is_empty(), "Should extract icons");
    }

    #[test]
    fn test_clean_disk_cache() {
        let temp_dir = std::env::temp_dir().join("notch_test_icon_cache");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);

        // Create 350 dummy cache files
        for i in 0..350 {
            let file_path = temp_dir.join(format!("app_{}_{}.png", i, 1000 + i));
            let _ = std::fs::write(&file_path, b"fake_png_data");
        }

        // Test pruning for a specific app
        let old_file = temp_dir.join("current_100.png");
        let new_file = "current_200.png";
        let _ = std::fs::write(&old_file, b"old_data");
        let _ = std::fs::write(temp_dir.join(new_file), b"new_data");

        clean_disk_cache(&temp_dir, "current", new_file);

        // Old file for current app should be removed
        assert!(!old_file.exists(), "Old version of current app icon should be removed");
        assert!(temp_dir.join(new_file).exists(), "New version of current app icon should remain");

        // Total count should be capped down to PRUNE_TARGET_FILES (200)
        let count = std::fs::read_dir(&temp_dir).unwrap().flatten().count();
        assert!(count <= PRUNE_TARGET_FILES + 1, "Cache should be pruned to limit, got {}", count);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_missing_and_generic_icons() {
        let none_icon = extract_icon(r"C:\fake\nonexistent_shortcut.lnk", "");
        assert!(none_icon.is_none(), "Nonexistent shortcut should return None");

        let none_icon2 = extract_icon("", r"C:\fake\nonexistent_target.exe");
        assert!(none_icon2.is_none(), "Nonexistent target should return None");
    }

    #[test]
    fn test_skip_name() {
        assert!(!should_skip_name("ZZ Test App"));
        assert!(!should_skip_name("Command Prompt"));
        assert!(!should_skip_name("7-Zip File Manager"));
        assert!(should_skip_name("Uninstall App"));
        assert!(should_skip_name("Readme.txt"));
        assert!(should_skip_name("Help and Support"));
        assert!(should_skip_name("Documentation"));
    }

    #[test]
    fn checked_bitmap_buf_len_rejects_overflow_and_invalid_dims() {
        assert_eq!(checked_bitmap_buf_len(0, 32), None);
        assert_eq!(checked_bitmap_buf_len(32, 0), None);
        assert_eq!(checked_bitmap_buf_len(-4, 32), None);
        assert_eq!(checked_bitmap_buf_len(32, i32::MIN), None);
        assert_eq!(checked_bitmap_buf_len(65536, 65536), None);
        assert_eq!(checked_bitmap_buf_len(32, -32), Some((32, 32, 4096)));
    }
}
