// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

const CRASH_LOG_MAX_BYTES: u64 = 256 * 1024;

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
            let path = std::path::PathBuf::from(dir)
                .join("Akari Notch")
                .join("crash.log");
            append_crash_log(&path, &format_panic_entry(info));
        }
        prev(info);
    }));
}

fn format_panic_entry(info: &std::panic::PanicHookInfo<'_>) -> String {
    let ts = utc_timestamp_now();
    let current = std::thread::current();
    let thread_name = current.name().unwrap_or("<unnamed>");
    let msg = info
        .payload()
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
        .unwrap_or("<non-string panic payload>");
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_else(|| "<unknown>".to_string());
    let backtrace = std::backtrace::Backtrace::force_capture();
    format!(
        "[{ts}] thread='{thread_name}' location={location}\nmessage: {msg}\nbacktrace:\n{backtrace}\n---\n"
    )
}

fn append_crash_log(path: &std::path::Path, entry: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let truncate = std::fs::metadata(path)
        .map(|m| m.len() > CRASH_LOG_MAX_BYTES)
        .unwrap_or(false);
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    if let Ok(mut file) = opts.open(path) {
        let _ = std::io::Write::write_all(&mut file, entry.as_bytes());
    }
}

fn utc_timestamp_now() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3_600;
    let min = (secs_of_day % 3_600) / 60;
    let sec = secs_of_day % 60;

    let z = days.saturating_add(719_468);
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

fn main() {
    install_panic_hook();
    // Elevated helper call from "Unlock FPS": grant rights and exit. Must run
    // before run(), otherwise single-instance would hand it to the running app.
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, sid] = args.as_slice() {
        if flag == "--fps-unlock" {
            std::process::exit(notch_lib::fps_elevated_unlock(sid));
        }
    }
    notch_lib::run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_log_creates_appends_and_truncates_above_limit() {
        let dir = std::env::temp_dir().join(format!("notch-crash-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log_path = dir.join("Akari Notch").join("crash.log");

        append_crash_log(&log_path, "first\n");
        append_crash_log(&log_path, "second\n");
        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), "first\nsecond\n");

        let oversized = "x".repeat(CRASH_LOG_MAX_BYTES as usize + 1);
        std::fs::write(&log_path, oversized).unwrap();
        append_crash_log(&log_path, "after-truncate\n");
        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), "after-truncate\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
