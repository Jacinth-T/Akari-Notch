use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE_NAME: PCWSTR = w!("Akari Notch");

pub fn is_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let res = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, None);
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_SET_VALUE, &mut hkey)
            .ok()
            .map_err(|e| e.to_string())?;
        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let val = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = val.encode_utf16().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| e.to_string())
        } else {
            let st = RegDeleteValueW(hkey, VALUE_NAME);
            if st.0 == 0 || st.0 == 2 {
                Ok(())
            } else {
                st.ok().map_err(|e| e.to_string())
            }
        };
        let _ = RegCloseKey(hkey);
        res
    }
}

/// Enables autostart once on first launch; matches original `lib.rs` marker in app_data_dir.
pub fn enable_once(app_data_dir: &Path) {
    let marker = app_data_dir.join("autostart-initialized");
    if marker.exists() {
        return;
    }
    if set_enabled(true).is_ok() {
        let _ = std::fs::create_dir_all(app_data_dir);
        let _ = std::fs::write(marker, "");
    }
}
