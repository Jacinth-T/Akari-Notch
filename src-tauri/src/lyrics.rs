//! Synced lyrics via LRCLIB (`https://lrclib.net/api/search`).
//!
//! Pure helpers handle title/artist cleanup, candidate matching, and LRC parsing.
//! Results (`Some` and definitive `None`) are cached in memory per normalized
//! `(title, artist, rounded_duration)` key; transient errors are never cached.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;

const SEARCH_URL: &str = "https://lrclib.net/api/search";
const TIMEOUT: Duration = Duration::from_secs(8);
const DURATION_TOLERANCE_SECS: f64 = 3.0;
const CACHE_LIMIT: usize = 200;

/// Single timestamped lyric line (seconds, text). Empty text clears the display.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
    #[serde(default)]
    pub romanized: bool,
}

#[derive(Default)]
pub struct LyricsState {
    cache: Mutex<HashMap<(String, String, u64), Option<Vec<LyricLine>>>>,
}

/// Lenient representation of an entry returned by LRCLIB `/api/search`.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrclibEntry {
    #[serde(default)]
    pub track_name: Option<String>,
    #[serde(default)]
    pub artist_name: Option<String>,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: Option<bool>,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
}

/// Fetches synced lyrics from LRCLIB for `(title, artist, duration)`.
/// `Ok(None)` = definitive no usable lyrics; `Err` = transient failure (not cached).
#[tauri::command]
pub async fn lyrics_get(
    title: String,
    artist: String,
    duration: f64,
    state: State<'_, LyricsState>,
) -> Result<Option<Vec<LyricLine>>, String> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(None);
    }

    let (cleaned_title, cleaned_artist) = clean_metadata(&title, &artist);
    let norm_title = normalize(&cleaned_title);
    if norm_title.is_empty() {
        return Ok(None);
    }
    let key = (norm_title, normalize(&cleaned_artist), duration.round() as u64);

    if let Some(cached) = state.cache.lock().unwrap().get(&key).cloned() {
        return Ok(cached);
    }

    let user_agent = format!(
        "AkariNotch/{} (https://github.com/Jacinth-T/Akari-Notch)",
        env!("CARGO_PKG_VERSION")
    );
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(user_agent)
        .build()
        .map_err(|e| format!("network:{e}"))?;

    let mut url = format!("{SEARCH_URL}?track_name={}", url_encode(&cleaned_title));
    if !cleaned_artist.is_empty() {
        url.push_str("&artist_name=");
        url.push_str(&url_encode(&cleaned_artist));
    }

    let res = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("network:{e}"))?;

    let status = res.status().as_u16();
    if status == 404 {
        insert_cache(&state, key, None);
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("HTTP {status}"));
    }

    let entries: Vec<LrclibEntry> = res.json().await.map_err(|e| format!("parse:{e}"))?;
    let parsed = select_candidate(&entries, &cleaned_title, duration)
        .and_then(|entry| entry.synced_lyrics.as_deref())
        .map(parse_lrc)
        .filter(|lines| !lines.is_empty());

    let parsed = match parsed {
        Some(lines) => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || {
                let _ = tx.send(romanize_lines(lines));
            });
            Some(rx.await.map_err(|e| format!("task:{e}"))?)
        }
        None => None,
    };

    insert_cache(&state, key, parsed.clone());
    Ok(parsed)
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn insert_cache(
    state: &LyricsState,
    key: (String, String, u64),
    value: Option<Vec<LyricLine>>,
) {
    let mut cache = state.cache.lock().unwrap();
    if cache.len() >= CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(key, value);
}

const NOISE_WORDS: &[&str] = &[
    "official",
    "video",
    "lyric",
    "lyrics",
    "audio",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "remaster",
    "remastered",
];

/// Cleans GSMTC title and artist metadata for LRCLIB search.
pub fn clean_metadata(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut title = raw_title.trim().to_string();
    let mut artist = raw_artist.trim().to_string();

    if artist.is_empty() {
        if let Some((a, t)) = title.split_once(" - ") {
            artist = a.trim().to_string();
            title = t.trim().to_string();
        }
    }

    artist = strip_trailing_topic(&artist);
    title = strip_noise_groups(&title);
    title = strip_trailing_feat(&title);
    title = collapse_spaces(&title);

    (title, artist)
}

fn strip_trailing_topic(artist: &str) -> String {
    let trimmed = artist.trim();
    if trimmed.len() >= 8 && trimmed[trimmed.len() - 8..].eq_ignore_ascii_case(" - Topic") {
        trimmed[..trimmed.len() - 8].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_noise_group(inner: &str) -> bool {
    let words: Vec<String> = inner
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if words.iter().any(|w| NOISE_WORDS.contains(&w.as_str())) {
        return true;
    }
    words.windows(2).any(|pair| pair[0] == "music" && pair[1] == "video")
}

fn strip_noise_groups(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut i = 0;

    while i < chars.len() {
        let (byte_idx, ch) = chars[i];
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            if let Some(rel_end) = chars[i + 1..].iter().position(|&(_, c)| c == close) {
                let end_pos = i + 1 + rel_end;
                let inner_start = byte_idx + ch.len_utf8();
                let inner_end = chars[end_pos].0;
                let inner = &input[inner_start..inner_end];
                if is_noise_group(inner) {
                    i = end_pos + 1;
                    continue;
                }
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn is_feat_prefix(s: &str) -> bool {
    let lower = s.trim_start().to_ascii_lowercase();
    lower.starts_with("feat.")
        || lower.starts_with("feat ")
        || lower.starts_with("ft.")
        || lower.starts_with("ft ")
        || lower.starts_with("featuring ")
}

fn strip_trailing_feat(input: &str) -> String {
    let mut s = input.trim().to_string();

    // Remove trailing parenthesized/bracketed feat. groups, e.g. "Song (feat. X)".
    loop {
        let trimmed = s.trim_end();
        let Some(last) = trimmed.chars().last() else { break };
        if last != ')' && last != ']' {
            break;
        }
        let open = if last == ')' { '(' } else { '[' };
        let Some(open_idx) = trimmed.rfind(open) else { break };
        let inner = &trimmed[open_idx + 1..trimmed.len() - 1];
        if is_feat_prefix(inner) {
            s = trimmed[..open_idx].trim_end().to_string();
        } else {
            break;
        }
    }

    // Remove trailing unbracketed " feat. ...", " ft. ...", " featuring ...".
    let lower = s.to_ascii_lowercase();
    let markers = [" feat. ", " feat ", " ft. ", " ft ", " featuring "];
    if let Some(cut) = markers.iter().filter_map(|m| lower.find(m)).min() {
        s = s[..cut].trim_end().to_string();
    }

    s
}

fn collapse_spaces(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercases and keeps only alphanumeric characters for loose title matching and cache keys.
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Picks the best matching LRCLIB entry by duration proximity after filtering.
pub fn select_candidate<'a>(
    entries: &'a [LrclibEntry],
    cleaned_title: &str,
    duration: f64,
) -> Option<&'a LrclibEntry> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let target = normalize(cleaned_title);
    if target.is_empty() {
        return None;
    }

    entries
        .iter()
        .filter(|e| !e.instrumental.unwrap_or(false))
        .filter(|e| e.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty()))
        .filter_map(|e| {
            let entry_dur = e.duration?;
            if !entry_dur.is_finite() {
                return None;
            }
            let diff = (entry_dur - duration).abs();
            if diff > DURATION_TOLERANCE_SECS {
                return None;
            }
            let entry_title = normalize(e.track_name.as_deref().unwrap_or(""));
            if entry_title.is_empty() {
                return None;
            }
            if entry_title == target || entry_title.contains(&target) || target.contains(&entry_title) {
                Some((diff, e))
            } else {
                None
            }
        })
        .min_by(|(da, _), (db, _)| da.total_cmp(db))
        .map(|(_, e)| e)
}

/// Parses an LRC string into ascending timestamped lines.
pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();

    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut timestamps = Vec::new();

        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close) = after_open.find(']') else { break };
            let tag = &after_open[..close];
            let Some(secs) = parse_lrc_timestamp(tag) else {
                // Metadata tag such as [ar:...] or [offset:...] → stop parsing tags on this line.
                timestamps.clear();
                break;
            };
            timestamps.push(secs);
            rest = after_open[close + 1..].trim_start();
        }

        if timestamps.is_empty() {
            continue;
        }
        let text = rest.trim().to_string();
        for time in timestamps {
            lines.push(LyricLine { time, text: text.clone(), romanized: false });
        }
    }

    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<f64> {
    let (min_str, sec_str) = tag.split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (sec_int, sec_frac) = match sec_str.split_once('.') {
        Some((i, f)) => {
            if i.len() != 2 || !i.bytes().all(|b| b.is_ascii_digit()) || f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (i, Some(f))
        }
        None => {
            if sec_str.len() != 2 || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (sec_str, None)
        }
    };

    let mins: f64 = min_str.parse().ok()?;
    let secs: f64 = match sec_frac {
        Some(f) => format!("{sec_int}.{f}").parse().ok()?,
        None => sec_int.parse().ok()?,
    };
    if secs >= 60.0 {
        return None;
    }
    Some(mins * 60.0 + secs)
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30F6}' | '\u{30FC}')
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
}

fn has_kana(s: &str) -> bool {
    s.chars().any(is_kana)
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(is_cjk)
}

#[cfg(target_os = "windows")]
fn analyze_lines_sta(lines: &mut [LyricLine]) {
    use windows::core::HSTRING;
    use windows::Globalization::JapanesePhoneticAnalyzer;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // RPC_E_CHANGED_MODE (0x80010106): current thread is already MTA; callers run us on a fresh thread.
    let com_init = com_hr.is_ok();

    for line in lines.iter_mut() {
        if line.text.is_empty() || (!has_kana(&line.text) && !has_cjk(&line.text)) {
            continue;
        }
        let converted = (|| -> Option<String> {
            let words = JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(line.text.as_str())).ok()?;
            let mut out = String::new();
            let mut prev_was_word = false;

            for word in words {
                let disp = word.DisplayText().ok()?.to_string();
                let yomi = word.YomiText().ok()?.to_string();
                let phrase_start = word.IsPhraseStart().unwrap_or(false);

                if has_cjk(&yomi) {
                    return None;
                }

                let source = if has_kana(&yomi) { yomi.as_str() } else { disp.as_str() };
                let piece = kana_to_romaji(source);
                let piece_trimmed = piece.trim();
                if piece_trimmed.is_empty() {
                    continue;
                }

                let starts_punct = piece_trimmed.chars().next().is_some_and(is_closing_or_punct);
                let prev_ends_open = out.chars().last().is_some_and(is_opening_bracket);
                let prev_ends_space = out.ends_with(' ');

                if prev_was_word && phrase_start && !starts_punct && !prev_ends_open && !prev_ends_space {
                    out.push(' ');
                } else if prev_was_word && !starts_punct && !prev_ends_open && !prev_ends_space {
                    let prev_ascii_alnum = out.chars().last().is_some_and(|c| c.is_ascii_alphanumeric());
                    let next_ascii_alnum = piece_trimmed.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
                    if prev_ascii_alnum && next_ascii_alnum && !has_kana(&disp) && !has_cjk(&disp) {
                        out.push(' ');
                    }
                }

                out.push_str(piece_trimmed);
                prev_was_word = true;
            }

            if has_cjk(&out) || has_kana(&out) {
                return None;
            }
            let cleaned = clean_romaji_spacing(&out);
            if cleaned.is_empty() { None } else { Some(cleaned) }
        })();

        if let Some(romaji) = converted {
            line.text = romaji;
            line.romanized = true;
        } else if let Some(romaji) = romanize_with_kakasi(&line.text) {
            line.text = romaji;
            line.romanized = true;
        } else if !has_cjk(&line.text) {
            let romaji = clean_romaji_spacing(&kana_to_romaji(&line.text));
            if !romaji.is_empty() {
                line.text = romaji;
                line.romanized = true;
            }
        }
    }

    if com_init {
        unsafe {
            CoUninitialize();
        }
    }
}

fn romanize_with_kakasi(line: &str) -> Option<String> {
    let res = kakasi::convert(line);
    if has_cjk(&res.romaji) || has_kana(&res.romaji) {
        return None;
    }
    let cleaned = clean_romaji_spacing(&res.romaji);
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

/// Romanizes Japanese lyrics if possible; leaves non-Japanese lines and
/// any line whose kanji cannot be resolved in the original Japanese script.
pub fn romanize_lines(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    if !lines.iter().any(|l| has_kana(&l.text)) {
        return lines;
    }

    #[cfg(target_os = "windows")]
    {
        // Run on a dedicated thread so STA activation succeeds even if caller thread is MTA.
        let handle = std::thread::spawn(move || {
            let mut lines = lines;
            analyze_lines_sta(&mut lines);
            lines
        });
        return handle.join().unwrap_or_default();
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut lines = lines;
        for line in &mut lines {
            if !line.text.is_empty() && has_kana(&line.text) && !has_cjk(&line.text) {
                let romaji = clean_romaji_spacing(&kana_to_romaji(&line.text));
                if !romaji.is_empty() {
                    line.text = romaji;
                    line.romanized = true;
                }
            }
        }
        lines
    }
}

fn is_closing_or_punct(c: char) -> bool {
    matches!(c, ',' | '.' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '"' | '\'')
}

fn is_opening_bracket(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '"')
}

fn clean_romaji_spacing(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() && !word.chars().next().is_some_and(is_closing_or_punct) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.trim().to_string()
}

fn to_hiragana(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

fn normalize_jp_char(c: char) -> char {
    match c {
        '\u{3000}' | '\u{30FB}' => ' ',
        '\u{3001}' => ',',
        '\u{3002}' => '.',
        '\u{300C}' | '\u{300D}' | '\u{300E}' | '\u{300F}' => '"',
        '\u{301C}' | '\u{FF5E}' => '~',
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => to_hiragana(c),
    }
}

/// Deterministic Modified Hepburn Kana-to-Romaji converter (pure ASCII for font consistency).
pub fn kana_to_romaji(input: &str) -> String {
    let chars: Vec<char> = input.chars().map(normalize_jp_char).collect();
    let mut out = String::with_capacity(chars.len() * 2);
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        // Long vowel mark ー: repeat previous vowel if present.
        if ch == '\u{30FC}' {
            if let Some(last) = out.chars().last() {
                if matches!(last, 'a' | 'i' | 'u' | 'e' | 'o') {
                    out.push(last);
                }
            }
            i += 1;
            continue;
        }

        // Sokuon っ: double the initial consonant of the following syllable.
        if ch == 'っ' {
            if i + 1 < chars.len() {
                if let Some((rom, _)) = lookup_kana(&chars[i + 1..]) {
                    if rom.starts_with("ch") {
                        out.push('t');
                    } else if let Some(first) = rom.chars().next() {
                        if first.is_ascii_alphabetic() && !matches!(first, 'a' | 'i' | 'u' | 'e' | 'o' | 'n') {
                            out.push(first);
                        }
                    }
                }
            }
            i += 1;
            continue;
        }

        // Syllabic ん: emit n' before vowel or y to keep syllable boundaries clear.
        if ch == 'ん' {
            out.push('n');
            if i + 1 < chars.len() {
                if let Some((rom, _)) = lookup_kana(&chars[i + 1..]) {
                    if rom.starts_with(|c| matches!(c, 'a' | 'i' | 'u' | 'e' | 'o' | 'y')) {
                        out.push('\'');
                    }
                }
            }
            i += 1;
            continue;
        }

        if let Some((rom, len)) = lookup_kana(&chars[i..]) {
            out.push_str(rom);
            i += len;
        } else {
            out.push(ch);
            i += 1;
        }
    }

    out
}

fn lookup_kana(slice: &[char]) -> Option<(&'static str, usize)> {
    if slice.len() >= 2 {
        let digraph = match (slice[0], slice[1]) {
            ('き', 'ゃ') => Some("kya"),
            ('き', 'ゅ') => Some("kyu"),
            ('き', 'ょ') => Some("kyo"),
            ('ぎ', 'ゃ') => Some("gya"),
            ('ぎ', 'ゅ') => Some("gyu"),
            ('ぎ', 'ょ') => Some("gyo"),
            ('し', 'ゃ') => Some("sha"),
            ('し', 'ゅ') => Some("shu"),
            ('し', 'ょ') => Some("sho"),
            ('し', 'ぇ') => Some("she"),
            ('じ', 'ゃ') => Some("ja"),
            ('じ', 'ゅ') => Some("ju"),
            ('じ', 'ょ') => Some("jo"),
            ('じ', 'ぇ') => Some("je"),
            ('ち', 'ゃ') => Some("cha"),
            ('ち', 'ゅ') => Some("chu"),
            ('ち', 'ょ') => Some("cho"),
            ('ち', 'ぇ') => Some("che"),
            ('ぢ', 'ゃ') => Some("ja"),
            ('ぢ', 'ゅ') => Some("ju"),
            ('ぢ', 'ょ') => Some("jo"),
            ('に', 'ゃ') => Some("nya"),
            ('に', 'ゅ') => Some("nyu"),
            ('に', 'ょ') => Some("nyo"),
            ('ひ', 'ゃ') => Some("hya"),
            ('ひ', 'ゅ') => Some("hyu"),
            ('ひ', 'ょ') => Some("hyo"),
            ('び', 'ゃ') => Some("bya"),
            ('び', 'ゅ') => Some("byu"),
            ('び', 'ょ') => Some("byo"),
            ('ぴ', 'ゃ') => Some("pya"),
            ('ぴ', 'ゅ') => Some("pyu"),
            ('ぴ', 'ょ') => Some("pyo"),
            ('み', 'ゃ') => Some("mya"),
            ('み', 'ゅ') => Some("myu"),
            ('み', 'ょ') => Some("myo"),
            ('り', 'ゃ') => Some("rya"),
            ('り', 'ゅ') => Some("ryu"),
            ('り', 'ょ') => Some("ryo"),
            ('ふ', 'ぁ') => Some("fa"),
            ('ふ', 'ぃ') => Some("fi"),
            ('ふ', 'ぇ') => Some("fe"),
            ('ふ', 'ぉ') => Some("fo"),
            ('ふ', 'ゅ') => Some("fyu"),
            ('て', 'ぃ') => Some("ti"),
            ('て', 'ゅ') => Some("tyu"),
            ('で', 'ぃ') => Some("di"),
            ('で', 'ゅ') => Some("dyu"),
            ('と', 'ぅ') => Some("tu"),
            ('ど', 'ぅ') => Some("du"),
            ('う', 'ぃ') => Some("wi"),
            ('う', 'ぇ') => Some("we"),
            ('う', 'ぉ') => Some("wo"),
            ('ゔ', 'ぁ') => Some("va"),
            ('ゔ', 'ぃ') => Some("vi"),
            ('ゔ', 'ぇ') => Some("ve"),
            ('ゔ', 'ぉ') => Some("vo"),
            ('ゔ', 'ゅ') => Some("vyu"),
            ('つ', 'ぁ') => Some("tsa"),
            ('つ', 'ぃ') => Some("tsi"),
            ('つ', 'ぇ') => Some("tse"),
            ('つ', 'ぉ') => Some("tso"),
            ('い', 'ぇ') => Some("ye"),
            ('く', 'ぁ') => Some("kwa"),
            ('く', 'ぃ') => Some("kwi"),
            ('く', 'ぇ') => Some("kwe"),
            ('く', 'ぉ') => Some("kwo"),
            ('ぐ', 'ぁ') => Some("gwa"),
            _ => None,
        };
        if let Some(rom) = digraph {
            return Some((rom, 2));
        }
    }

    let single = match slice[0] {
        'あ' | 'ぁ' => "a",
        'い' | 'ぃ' => "i",
        'う' | 'ぅ' => "u",
        'え' | 'ぇ' => "e",
        'お' | 'ぉ' => "o",
        'か' => "ka",
        'き' => "ki",
        'く' => "ku",
        'け' => "ke",
        'こ' => "ko",
        'が' => "ga",
        'ぎ' => "gi",
        'ぐ' => "gu",
        'げ' => "ge",
        'ご' => "go",
        'さ' => "sa",
        'し' => "shi",
        'す' => "su",
        'せ' => "se",
        'そ' => "so",
        'ざ' => "za",
        'じ' => "ji",
        'ず' => "zu",
        'ぜ' => "ze",
        'ぞ' => "zo",
        'た' => "ta",
        'ち' => "chi",
        'つ' => "tsu",
        'て' => "te",
        'と' => "to",
        'だ' => "da",
        'ぢ' => "ji",
        'づ' => "zu",
        'で' => "de",
        'ど' => "do",
        'な' => "na",
        'に' => "ni",
        'ぬ' => "nu",
        'ね' => "ne",
        'の' => "no",
        'は' => "ha",
        'ひ' => "hi",
        'ふ' => "fu",
        'へ' => "he",
        'ほ' => "ho",
        'ば' => "ba",
        'び' => "bi",
        'ぶ' => "bu",
        'べ' => "be",
        'ぼ' => "bo",
        'ぱ' => "pa",
        'ぴ' => "pi",
        'ぷ' => "pu",
        'ぺ' => "pe",
        'ぽ' => "po",
        'ま' => "ma",
        'み' => "mi",
        'む' => "mu",
        'め' => "me",
        'も' => "mo",
        'や' | 'ゃ' => "ya",
        'ゆ' | 'ゅ' => "yu",
        'よ' | 'ょ' => "yo",
        'ら' => "ra",
        'り' => "ri",
        'る' => "ru",
        'れ' => "re",
        'ろ' => "ro",
        'わ' | 'ゎ' => "wa",
        'ゐ' => "wi",
        'ゑ' => "we",
        'を' => "o",
        'ゔ' => "vu",
        _ => return None,
    };
    Some((single, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(track: &str, duration: f64, instrumental: bool, synced: Option<&str>) -> LrclibEntry {
        LrclibEntry {
            track_name: Some(track.to_string()),
            artist_name: Some("Artist".to_string()),
            album_name: Some("Album".to_string()),
            duration: Some(duration),
            instrumental: Some(instrumental),
            plain_lyrics: None,
            synced_lyrics: synced.map(str::to_string),
        }
    }

    #[test]
    fn cleanup_strips_noise_groups_feat_and_topic() {
        assert_eq!(
            clean_metadata("Midnight City (Official Video) [4K]", "M83 - Topic"),
            ("Midnight City".to_string(), "M83".to_string())
        );
        assert_eq!(
            clean_metadata("Blinding Lights [Official Audio] (Remastered 2021)", "The Weeknd"),
            ("Blinding Lights".to_string(), "The Weeknd".to_string())
        );
        assert_eq!(
            clean_metadata("Song (Official Music Video) feat. Someone", "Artist"),
            ("Song".to_string(), "Artist".to_string())
        );
        assert_eq!(
            clean_metadata("Track (feat. Guest) [Lyric Video]", "Artist"),
            ("Track".to_string(), "Artist".to_string())
        );
        assert_eq!(
            clean_metadata("Radiohead - Creep (Visualizer)", ""),
            ("Creep".to_string(), "Radiohead".to_string())
        );
        assert_eq!(
            clean_metadata("Featuring You (Acoustic)", "Band"),
            ("Featuring You (Acoustic)".to_string(), "Band".to_string())
        );
    }

    #[test]
    fn candidate_selection_filters_and_picks_closest_duration() {
        let entries = vec![
            entry("Midnight City", 243.0, true, Some("[00:10.00] line")), // instrumental
            entry("Midnight City", 243.0, false, None),                   // null synced
            entry("Midnight City", 243.0, false, Some("   ")),            // empty synced
            entry("Midnight City", 246.5, false, Some("[00:10.00] far")), // outside 3.0s
            entry("Completely Different", 243.0, false, Some("[00:10.00] wrong")), // title mismatch
            entry("Midnight City (2011)", 244.8, false, Some("[00:10.00] second")),
            entry("Midnight City", 243.6, false, Some("[00:10.00] best")),
        ];

        let picked = select_candidate(&entries, "Midnight City", 243.0).expect("expected candidate");
        assert_eq!(picked.synced_lyrics.as_deref(), Some("[00:10.00] best"));
    }

    #[test]
    fn candidate_selection_handles_tolerance_bounds_and_ties() {
        let at_edge = vec![entry("Song", 203.0, false, Some("[00:05.00] ok"))];
        assert!(select_candidate(&at_edge, "Song", 200.0).is_some());

        let over_edge = vec![entry("Song", 203.1, false, Some("[00:05.00] too far"))];
        assert!(select_candidate(&over_edge, "Song", 200.0).is_none());

        // Tie on duration difference (both 1.0s away): keeps the earlier match.
        let tie = vec![
            entry("Song", 199.0, false, Some("[00:05.00] first")),
            entry("Song", 201.0, false, Some("[00:05.00] second")),
        ];
        let picked = select_candidate(&tie, "Song", 200.0).unwrap();
        assert_eq!(picked.synced_lyrics.as_deref(), Some("[00:05.00] first"));

        assert!(select_candidate(&tie, "Song", 0.0).is_none());
    }

    #[test]
    fn lrc_parser_handles_multi_timestamps_metadata_empty_lines_and_sorting() {
        let lrc = "\
[ar:M83]
[ti:Midnight City]
[offset:+250]
[00:45.50][00:12.34]Waiting in a car
[00:25]
[00:18.125]Waiting for a ride in the dark
";
        let lines = parse_lrc(lrc);
        assert_eq!(
            lines,
            vec![
                LyricLine { time: 12.34, text: "Waiting in a car".to_string(), romanized: false },
                LyricLine { time: 18.125, text: "Waiting for a ride in the dark".to_string(), romanized: false },
                LyricLine { time: 25.0, text: String::new(), romanized: false },
                LyricLine { time: 45.5, text: "Waiting in a car".to_string(), romanized: false },
            ]
        );
    }

    #[test]
    fn lenient_deserialization_handles_null_and_missing_fields() {
        let raw = r#"[
            { "trackName": null, "duration": null, "instrumental": null, "syncedLyrics": null },
            { "trackName": "Song", "duration": 120.5, "syncedLyrics": "[00:01.00] hi" }
        ]"#;
        let parsed: Vec<LrclibEntry> = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.len(), 2);
        let picked = select_candidate(&parsed, "Song", 120.0).unwrap();
        assert_eq!(picked.track_name.as_deref(), Some("Song"));
    }

    #[test]
    fn plain_lyrics_only_returns_no_candidate_and_cache_clears_above_limit() {
        let plain_only = vec![LrclibEntry {
            track_name: Some("Song".to_string()),
            artist_name: Some("Artist".to_string()),
            album_name: None,
            duration: Some(120.0),
            instrumental: Some(false),
            plain_lyrics: Some("Just plain lyrics\nLine two".to_string()),
            synced_lyrics: None,
        }];
        assert!(select_candidate(&plain_only, "Song", 120.0).is_none());

        let state = LyricsState::default();
        for i in 0..CACHE_LIMIT {
            insert_cache(&state, (format!("t{i}"), "a".to_string(), 100), None);
        }
        assert_eq!(state.cache.lock().unwrap().len(), CACHE_LIMIT);
        insert_cache(&state, ("overflow".to_string(), "a".to_string(), 100), None);
        assert_eq!(state.cache.lock().unwrap().len(), 1);
    }

    #[test]
    fn kana_to_romaji_handles_hepburn_sokuon_chouon_and_n() {
        assert_eq!(kana_to_romaji("さくら"), "sakura");
        assert_eq!(kana_to_romaji("しゃしん"), "shashin");
        assert_eq!(kana_to_romaji("ちゃいろ"), "chairo");
        assert_eq!(kana_to_romaji("きって"), "kitte");
        assert_eq!(kana_to_romaji("まっちゃ"), "matcha");
        assert_eq!(kana_to_romaji("しんや"), "shin'ya");
        assert_eq!(kana_to_romaji("スター"), "sutaa");
        assert_eq!(kana_to_romaji("パーティー"), "paatii");
        assert_eq!(kana_to_romaji("カフェ"), "kafe");
    }

    #[test]
    fn romanize_lines_keeps_chinese_and_romanizes_japanese() {
        let chinese = vec![LyricLine { time: 1.0, text: "我的歌声里".to_string(), romanized: false }];
        let out_zh = romanize_lines(chinese.clone());
        assert_eq!(out_zh, chinese);
        assert!(!out_zh[0].romanized);

        let kana_only = vec![LyricLine { time: 1.0, text: "きらきら ひかる".to_string(), romanized: false }];
        let out_kana = romanize_lines(kana_only);
        assert_eq!(out_kana[0].text, "kirakira hikaru");
        assert!(out_kana[0].romanized);

        // Kanji line on Windows: either cleanly romanized (no kana/cjk left) or falls back to original Japanese.
        let kanji = vec![
            LyricLine { time: 1.0, text: "夜に駆ける".to_string(), romanized: false },
            LyricLine { time: 2.0, text: "今日の天気は晴れです".to_string(), romanized: false },
            LyricLine { time: 3.0, text: "さくら".to_string(), romanized: false },
            LyricLine { time: 4.0, text: "English bridge".to_string(), romanized: false },
        ];
        let out_jp = romanize_lines(kanji);
        println!("Japanese romanized samples: {:?} | {:?}", out_jp[0].text, out_jp[1].text);
        assert!(!has_cjk(&out_jp[0].text) && !has_kana(&out_jp[0].text));
        assert!(out_jp[0].romanized);
        assert!(!has_cjk(&out_jp[1].text) && !has_kana(&out_jp[1].text));
        assert!(out_jp[1].romanized);
        assert_eq!(out_jp[2].text, "sakura");
        assert!(out_jp[2].romanized);
        assert_eq!(out_jp[3].text, "English bridge");
        assert!(!out_jp[3].romanized);
    }
}
