//! Synced lyrics via LRCLIB (`https://lrclib.net/api/search`).
//!
//! Pure helpers handle title/artist cleanup, candidate matching, and LRC parsing.
//! Results (`Some` and definitive `None`) are cached in memory per normalized
//! `(title, artist, rounded_duration)` key; transient errors are never cached.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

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
    client: std::sync::OnceLock<Result<reqwest::Client, String>>,
}

impl LyricsState {
    fn client(&self) -> Result<&reqwest::Client, String> {
        self.client
            .get_or_init(|| {
                let user_agent = format!(
                    "AkariNotch/{} (https://github.com/Jacinth-T/Akari-Notch)",
                    env!("CARGO_PKG_VERSION")
                );
                reqwest::Client::builder()
                    .timeout(TIMEOUT)
                    .user_agent(user_agent)
                    .build()
                    .map_err(|e| format!("network:{e}"))
            })
            .as_ref()
            .map_err(Clone::clone)
    }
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
pub async fn lyrics_get(
    title: String,
    artist: String,
    duration: f64,
    state: &LyricsState,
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

    let client = state.client()?;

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

    let parsed = parsed.map(romanize_lines);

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
    const SUFFIX: &str = " - Topic";
    if let Some(prefix_len) = trimmed.len().checked_sub(SUFFIX.len()) {
        if let (Some(prefix), Some(suffix)) = (trimmed.get(..prefix_len), trimmed.get(prefix_len..)) {
            if suffix.eq_ignore_ascii_case(SUFFIX) {
                return prefix.trim().to_string();
            }
        }
    }
    trimmed.to_string()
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

fn romanize_with_kakasi(line: &str) -> Option<String> {
    let res = kakasi::convert(line);
    if has_cjk(&res.romaji) || has_kana(&res.romaji) {
        return None;
    }
    let cleaned = clean_romaji_spacing(&res.romaji);
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

/// Romanizes Japanese lyrics via `kakasi` if the song contains Kana; leaves
/// non-Japanese lines and any line with unresolved Kanji/Kana in original script.
pub fn romanize_lines(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    if !lines.iter().any(|l| has_kana(&l.text)) {
        return lines;
    }

    for line in &mut lines {
        if !line.text.is_empty() && (has_kana(&line.text) || has_cjk(&line.text)) {
            if let Some(romaji) = romanize_with_kakasi(&line.text) {
                line.text = romaji;
                line.romanized = true;
            }
        }
    }
    lines
}

fn is_closing_or_punct(c: char) -> bool {
    matches!(c, ',' | '.' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '"' | '\'')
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
    fn romanize_lines_keeps_chinese_and_romanizes_japanese() {
        let chinese = vec![LyricLine { time: 1.0, text: "我的歌声里".to_string(), romanized: false }];
        let out_zh = romanize_lines(chinese.clone());
        assert_eq!(out_zh, chinese);
        assert!(!out_zh[0].romanized);

        let jp = vec![
            LyricLine { time: 1.0, text: "夜に駆ける".to_string(), romanized: false },
            LyricLine { time: 2.0, text: "今日の天気は晴れです".to_string(), romanized: false },
            LyricLine { time: 3.0, text: "さくら".to_string(), romanized: false },
            LyricLine { time: 4.0, text: "きらきら ひかる".to_string(), romanized: false },
            LyricLine { time: 5.0, text: "English bridge".to_string(), romanized: false },
        ];
        let out_jp = romanize_lines(jp);
        assert_eq!(out_jp[0].text, "yoru ni kake ru");
        assert!(out_jp[0].romanized);
        assert_eq!(out_jp[1].text, "kyou no tenki ha hare desu");
        assert!(out_jp[1].romanized);
        assert_eq!(out_jp[2].text, "sakura");
        assert!(out_jp[2].romanized);
        assert_eq!(out_jp[3].text, "kirakira hikaru");
        assert!(out_jp[3].romanized);
        assert_eq!(out_jp[4].text, "English bridge");
        assert!(!out_jp[4].romanized);
    }

    #[test]
    fn romanize_lines_falls_back_on_unresolved_kanji() {
        // Rare kanji 齉 (U+9F49) is not in kakasi's dictionary → keeps original Japanese line.
        let jp = vec![
            LyricLine { time: 1.0, text: "さくら".to_string(), romanized: false },
            LyricLine { time: 2.0, text: "夜に齉".to_string(), romanized: false },
        ];
        let out = romanize_lines(jp);
        assert_eq!(out[0].text, "sakura");
        assert!(out[0].romanized);
        assert_eq!(out[1].text, "夜に齉");
        assert!(!out[1].romanized);
    }

    #[test]
    fn cleanup_handles_non_ascii_artists_and_topic_suffix() {
        assert_eq!(
            clean_metadata("Lemon", "米津玄師"),
            ("Lemon".to_string(), "米津玄師".to_string())
        );
        assert_eq!(
            clean_metadata("ただ君に晴れ", "ヨルシカ"),
            ("ただ君に晴れ".to_string(), "ヨルシカ".to_string())
        );
        assert_eq!(
            clean_metadata("Pretender", "Official髭男dism"),
            ("Pretender".to_string(), "Official髭男dism".to_string())
        );
        assert_eq!(
            clean_metadata("夜に駆ける", "YOASOBI - Topic"),
            ("夜に駆ける".to_string(), "YOASOBI".to_string())
        );
        assert_eq!(
            clean_metadata("Song", "Artist - topic"),
            ("Song".to_string(), "Artist".to_string())
        );
        assert_eq!(
            clean_metadata("感電", "米津玄師 - Topic"),
            ("感電".to_string(), "米津玄師".to_string())
        );
        assert_eq!(
            clean_metadata("Short", "Ado"),
            ("Short".to_string(), "Ado".to_string())
        );
    }
}
