use crate::state::{ClockFormat, TempUnit};

pub fn format_money(value: f64, currency: &str, signed: bool, compact: bool) -> String {
    let abs = value.abs();
    let sym = match currency {
        "EUR" => "€",
        "USD" => "$",
        "GBP" => "£",
        "JPY" => "¥",
        "CHF" => "CHF ",
        "" => "€",
        other => other,
    };
    let sign = if signed && abs >= 0.005 {
        if value < 0.0 { "-" } else { "+" }
    } else if value < -0.004 {
        "-"
    } else {
        ""
    };
    let num = if compact {
        group_thousands(&format!("{:.0}", abs))
    } else {
        group_thousands(&format!("{:.2}", abs))
    };
    if sym.chars().count() > 2 && !sym.ends_with(' ') {
        format!("{sign}{num} {sym}")
    } else {
        format!("{sign}{sym}{num}")
    }
}

pub fn format_number_en(value: f64, decimals: usize) -> String {
    group_thousands(&format!("{:.*}", decimals, value))
}

pub fn format_percent(value: f64, signed: bool) -> String {
    let sign = if signed && value.abs() >= 0.005 {
        if value < 0.0 { "-" } else { "+" }
    } else if value < -0.004 {
        "-"
    } else {
        ""
    };
    format!("{sign}{:.2}%", value.abs())
}

pub fn format_bytes(mut bytes: f64, digits: usize) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut i = 0;
    while bytes >= 1024.0 && i < UNITS.len() - 1 {
        bytes /= 1024.0;
        i += 1;
    }
    let d = if i == 0 { 0 } else { digits };
    format!("{:.*} {}", d, bytes, UNITS[i])
}

pub fn format_in(ms: i64) -> String {
    let min = (ms as f64 / 60_000.0).round().max(0.0) as i64;
    if min < 1 { return "now".into(); }
    if min < 60 { return format!("in {min} min"); }
    let h = min / 60;
    if h < 24 { return format!("in {h} h {} min", min % 60); }
    format!("in {} d {} h", h / 24, h % 24)
}

pub fn format_ago(ms: i64) -> String {
    let min = (ms as f64 / 60_000.0).round().max(0.0) as i64;
    if min < 1 { return "just now".into(); }
    if min < 60 { return format!("{min} min ago"); }
    let h = min / 60;
    if h < 24 { return format!("{h} h ago"); }
    format!("{} d ago", h / 24)
}

pub fn format_temp(celsius: f64, unit: TempUnit) -> String {
    let v = match unit {
        TempUnit::C => celsius,
        TempUnit::F => celsius * 9.0 / 5.0 + 32.0,
    };
    format!("{}°", v.round() as i32)
}

pub fn format_wind(kmh: f64, unit: TempUnit) -> String {
    match unit {
        TempUnit::F => format!("{} mph", (kmh / 1.609344).round() as i32),
        TempUnit::C => format!("{} km/h", kmh.round() as i32),
    }
}

pub fn format_mmss_floor(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn format_mmss_ceil(secs: f64) -> String {
    let s = secs.max(0.0).ceil() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn format_relative_short(copied_at_ms: u64, now_ms: u64) -> String {
    let s = now_ms.saturating_sub(copied_at_ms) / 1000;
    if s < 60 { return "Now".into(); }
    if s < 3600 { return format!("{} min", s / 60); }
    if s < 86_400 { return format!("{} h", s / 3600); }
    format!("{} d", s / 86_400)
}

pub fn format_time_parts_local(clock: ClockFormat) -> (String, &'static str) {
    let (h, m) = local_hm();
    format_time_hm(h, m, clock)
}

pub fn format_time_from_epoch_ms(epoch_ms: u64, clock: ClockFormat) -> String {
    let (h, m) = epoch_ms_to_local_hm(epoch_ms);
    let (t, p) = format_time_hm(h, m, clock);
    if p.is_empty() { t } else { format!("{t} {p}") }
}

pub fn format_time_hm(hour24: u16, minute: u16, clock: ClockFormat) -> (String, &'static str) {
    match clock {
        ClockFormat::H24 => (format!("{hour24:02}:{minute:02}"), ""),
        ClockFormat::H12 => {
            let period = if hour24 < 12 { "AM" } else { "PM" };
            let h = match hour24 % 12 { 0 => 12, x => x };
            (format!("{h}:{minute:02}"), period)
        }
    }
}

pub fn local_hm() -> (u16, u16) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let t = GetLocalTime();
        return (t.wHour, t.wMinute);
    }
    #[cfg(not(windows))]
    (0, 0)
}

pub fn local_date_long() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let t = GetLocalTime();
        let wd = match t.wDayOfWeek {
            0 => "Sunday", 1 => "Monday", 2 => "Tuesday", 3 => "Wednesday",
            4 => "Thursday", 5 => "Friday", _ => "Saturday",
        };
        let mo = match t.wMonth {
            1 => "January", 2 => "February", 3 => "March", 4 => "April",
            5 => "May", 6 => "June", 7 => "July", 8 => "August",
            9 => "September", 10 => "October", 11 => "November", _ => "December",
        };
        return format!("{wd} {} {mo}", t.wDay);
    }
    #[cfg(not(windows))]
    "Today".into()
}

pub fn local_today_iso() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let t = GetLocalTime();
        return format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    }
    #[cfg(not(windows))]
    "2026-01-01".into()
}

/// Converts "YYYY-MM-DD" to short English weekday ("Mon", "Tue", ...).
pub fn weekday_short(iso_date: &str) -> &'static str {
    let mut parts = iso_date.split('-');
    let (Some(y), Some(m), Some(d)) = (
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<i32>().ok()),
    ) else { return "" };
    // Sakamoto's algorithm (0 = Sun)
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1).clamp(0, 11) as usize] + d).rem_euclid(7);
    match w {
        0 => "Sun", 1 => "Mon", 2 => "Tue", 3 => "Wed", 4 => "Thu", 5 => "Fri", _ => "Sat",
    }
}

fn epoch_ms_to_local_hm(epoch_ms: u64) -> (u16, u16) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
        use windows::Win32::System::Time::FileTimeToSystemTime;
        // Unix epoch -> FILETIME (100ns ticks since 1601-01-01)
        let ticks = (epoch_ms.saturating_mul(10_000)).saturating_add(116_444_736_000_000_000);
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut lft = FILETIME::default();
        let mut st = windows::Win32::Foundation::SYSTEMTIME::default();
        if FileTimeToLocalFileTime(&ft, &mut lft).is_ok()
            && FileTimeToSystemTime(&lft, &mut st).is_ok()
        {
            return (st.wHour, st.wMinute);
        }
    }
    let secs = (epoch_ms / 1000) % 86_400;
    ((secs / 3600) as u16, ((secs % 3600) / 60) as u16)
}

fn group_thousands(s: &str) -> String {
    let (neg, rest) = match s.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", s),
    };
    let (int_part, frac) = match rest.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let mut out = String::with_capacity(s.len() + 4);
    out.push_str(neg);
    let len = int_part.len();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

#[cfg(test)]
mod batch4_format_tests {
    use super::format_money;

    #[test]
    fn eur_symbol_is_prefix() {
        assert_eq!(format_money(10.0, "EUR", false, false), "€10.00");
        assert_eq!(format_money(10.0, "USD", false, false), "$10.00");
        assert_eq!(format_money(10.0, "SEK", false, false), "10.00 SEK");
    }
}
