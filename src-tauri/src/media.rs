//! Now Playing via GlobalSystemMediaTransportControls (GSMTC).
//!
//! Covers everything Windows shows in its volume flyout: Spotify, browsers
//! (YouTube, SoundCloud …), Apple Music, VLC and so on. A thread polls the sessions
//! and emits `media://update` when something changes.
//! Polling instead of WinRT events: more robust when sessions switch, negligible cost.
//!
//! - The manager is requested fresh on every poll. A long-lived one goes stale when
//!   an app recreates its session (Spotify closed to the tray, reopened), and then
//!   keeps reporting the old status and position.
//! - Which session is shown: a playing one wins (Windows' current first, then the
//!   app shown before, then any). If nothing plays, the app shown before stays, so
//!   pausing with a media key doesn't make it jump to another app.
//! - Controls go to the shown app, not to whatever Windows considers current.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::DataReader;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    title: String,
    artist: String,
    /// Cover as a data URL, `None` if the app provides none.
    artwork: Option<String>,
    is_playing: bool,
    /// Seconds, already extrapolated to the time of the query.
    position: f64,
    /// Seconds; 0 = unknown (e.g. live streams).
    duration: f64,
    /// Does the app allow seeking? (Spotify, YouTube: yes; some players: no)
    can_seek: bool,
    app_id: String,
}

/// Last emitted state and when it was emitted.
#[derive(Default)]
pub struct MediaState(Mutex<Option<(NowPlaying, SystemTime)>>);

impl MediaState {
    fn app_id(&self) -> String {
        self.0.lock().unwrap().as_ref().map(|(np, _)| np.app_id.clone()).unwrap_or_default()
    }

    /// App ID and title of the shown session (mixer, "open the app").
    pub fn shown(&self) -> Option<(String, String)> {
        self.0.lock().unwrap().as_ref().map(|(np, _)| (np.app_id.clone(), np.title.clone()))
    }
}

/// The current state, with the position extrapolated to now.
#[tauri::command]
pub fn media_get(state: State<'_, MediaState>) -> Option<NowPlaying> {
    let (mut np, at) = state.0.lock().unwrap().clone()?;
    if np.is_playing {
        np.position += at.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0);
        if np.duration > 0.0 {
            np.position = np.position.min(np.duration);
        }
    }
    Some(np)
}

// Async so the blocking `join()` doesn't stall the main thread or async runtime workers.
#[tauri::command]
pub async fn media_control(state: State<'_, MediaState>, action: String, position: Option<f64>) -> Result<(), String> {
    let shown = state.app_id();
    tauri::async_runtime::spawn_blocking(move || {
        let run = || -> windows::core::Result<()> {
            let manager = SessionManager::RequestAsync()?.join()?;
            let session = match sessions(&manager).into_iter().find(|s| app_id(s) == shown) {
                Some(s) => s,
                None => manager.GetCurrentSession()?,
            };
            match action.as_str() {
                "toggle" => session.TryTogglePlayPauseAsync()?.join()?,
                "next" => session.TrySkipNextAsync()?.join()?,
                "previous" => session.TrySkipPreviousAsync()?.join()?,
                "seek" => {
                    // Position relative to the timeline start, in 100 ns ticks.
                    let start = session.GetTimelineProperties()?.StartTime()?.Duration;
                    let ticks = start + (position.unwrap_or(0.0).max(0.0) * 10_000_000.0) as i64;
                    session.TryChangePlaybackPositionAsync(ticks)?.join()?
                }
                _ => false,
            };
            Ok(())
        };
        run().map_err(|e| e.message())
    })
    .await
    .map_err(|e| e.to_string())?
}

const POLL: Duration = Duration::from_millis(400);
/// How long after a track change the cover keeps being re-read, so a late one replaces
/// whatever Windows showed first.
const ARTWORK_SETTLE: Duration = Duration::from_secs(10);
/// Drift beyond which a position counts as a seek and is sent again.
const SEEK_THRESHOLD: f64 = 1.5;
/// Largest CSS artwork display is 56x56 px (NowPlayingView); 2x cap = 128 px.
const ARTWORK_MAX_PX: u32 = 128;
const ARTWORK_JPEG_QUALITY: u8 = 85;

pub fn spawn(app: AppHandle) {
    thread::spawn(move || {
        let mut last: Option<NowPlaying> = None;
        let mut last_sent_at = SystemTime::now();
        let mut artwork = Artwork { key: String::new(), since: Instant::now(), fingerprint: None, data: None };
        // Requested once and reused: a new manager per poll is a cross-process
        // round trip every 400 ms. Dropped (and requested again) on an error.
        let mut manager: Option<SessionManager> = None;

        loop {
            if manager.is_none() {
                manager = SessionManager::RequestAsync().and_then(|op| op.join()).ok();
            }
            let Some(manager_ref) = manager.as_ref() else {
                thread::sleep(Duration::from_secs(2));
                continue;
            };
            let shown = last.as_ref().map(|np| np.app_id.as_str()).unwrap_or_default();
            let current = pick(manager_ref, shown).and_then(|session| read(&session, &mut artwork).ok());
            // Nothing found: is the manager still alive (e.g. after an Explorer restart)?
            if current.is_none() && manager_ref.GetSessions().is_err() {
                manager = None;
            }

            if changed(&last, &current, last_sent_at) {
                last_sent_at = SystemTime::now();
                *app.state::<MediaState>().0.lock().unwrap() = current.clone().map(|np| (np, last_sent_at));
                let _ = app.emit("media://update", &current);
                last = current;
            }
            thread::sleep(POLL);
        }
    });
}

fn sessions(manager: &SessionManager) -> Vec<Session> {
    manager.GetSessions().map(|list| list.into_iter().collect()).unwrap_or_default()
}

fn app_id(session: &Session) -> String {
    session.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default()
}

fn is_playing(session: &Session) -> bool {
    session.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).is_ok_and(|s| s == PlaybackStatus::Playing)
}

/// The session to show; `shown` is the app shown so far (see the module docs).
fn pick(manager: &SessionManager, shown: &str) -> Option<Session> {
    let current = manager.GetCurrentSession().ok();
    if current.as_ref().is_some_and(is_playing) {
        return current;
    }
    let all = sessions(manager);
    let by_shown = || all.iter().find(|s| app_id(s) == shown).cloned();
    by_shown()
        .filter(is_playing)
        .or_else(|| all.iter().find(|s| is_playing(s)).cloned())
        .or_else(by_shown)
        .or(current)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fingerprint {
    len: usize,
    hash: u64,
}

fn fingerprint_bytes(bytes: &[u8]) -> Fingerprint {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    Fingerprint { len: bytes.len(), hash: hasher.finish() }
}

/// Cover of the shown track: reloaded on a track change and for a while after it.
struct Artwork {
    key: String,
    since: Instant,
    fingerprint: Option<Fingerprint>,
    data: Option<String>,
}

impl Artwork {
    /// Updates cached cover data only when the raw bytes fingerprint changes.
    fn update_from_bytes(&mut self, bytes: &[u8]) -> bool {
        let fp = fingerprint_bytes(bytes);
        if self.fingerprint == Some(fp) && self.data.is_some() {
            return false;
        }
        self.data = Some(encode_artwork_data_url(bytes));
        self.fingerprint = Some(fp);
        true
    }

    fn clear(&mut self) {
        self.fingerprint = None;
        self.data = None;
    }

    /// Whether the thumbnail should be polled for `key` at `now`.
    /// Always true on a track change; afterwards only during `ARTWORK_SETTLE` so
    /// late-arriving covers appear without re-reading missing ones forever.
    fn should_refresh(&self, key: &str, now: Instant) -> bool {
        self.key != key || now.saturating_duration_since(self.since) < ARTWORK_SETTLE
    }

    /// Refreshes the cover when `key` changes or is still within `ARTWORK_SETTLE`.
    /// Returns whether `fetch` was invoked.
    fn sync_thumbnail(&mut self, key: &str, now: Instant, fetch: impl FnOnce() -> Option<Vec<u8>>) -> bool {
        if !self.should_refresh(key, now) {
            return false;
        }
        if self.key != key {
            self.key = key.to_string();
            self.since = now;
            self.clear();
        }
        match fetch() {
            Some(bytes) => {
                self.update_from_bytes(&bytes);
            }
            None => self.clear(),
        }
        true
    }
}

fn read(session: &Session, artwork: &mut Artwork) -> windows::core::Result<NowPlaying> {
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string();
    let artist = props.Artist()?.to_string();
    let app_id = session.SourceAppUserModelId()?.to_string();

    let key = format!("{app_id}\u{1}{title}\u{1}{artist}");
    // Some apps deliver the cover shortly after the title, and until then
    // Windows may still hand out the previous track's cover (Spotifast).
    artwork.sync_thumbnail(&key, Instant::now(), || {
        props.Thumbnail().ok().and_then(|t| read_thumbnail_bytes(&t).ok())
    });

    let playback = session.GetPlaybackInfo()?;
    let is_playing = playback.PlaybackStatus()? == PlaybackStatus::Playing;
    let can_seek = playback.Controls().and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false);
    let timeline = session.GetTimelineProperties()?;
    let duration = ticks_to_secs(timeline.EndTime()?.Duration - timeline.StartTime()?.Duration);
    let mut position = ticks_to_secs(timeline.Position()?.Duration);

    // GSMTC reports the position only sporadically, so extrapolate to now.
    if is_playing {
        let updated = timeline.LastUpdatedTime()?.UniversalTime;
        let elapsed = ticks_to_secs(now_filetime() - updated);
        if updated > 0 && (0.0..86_400.0).contains(&elapsed) {
            position += elapsed;
        }
    }
    if duration > 0.0 {
        position = position.clamp(0.0, duration);
    }

    Ok(NowPlaying { title, artist, artwork: artwork.data.clone(), is_playing, position, duration, can_seek, app_id })
}

const MAX_THUMBNAIL_BYTES: u32 = 16 * 1024 * 1024;

fn validate_thumbnail_size(size: u64) -> Option<u32> {
    let size_u32 = u32::try_from(size).ok()?;
    (size_u32 > 0 && size_u32 <= MAX_THUMBNAIL_BYTES).then_some(size_u32)
}

fn read_thumbnail_bytes(reference: &windows::Storage::Streams::IRandomAccessStreamReference) -> windows::core::Result<Vec<u8>> {
    let stream = reference.OpenReadAsync()?.join()?;
    let size_u32 = validate_thumbnail_size(stream.Size()?).ok_or_else(windows::core::Error::empty)?;
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size_u32)?.join()?;
    let mut bytes = vec![0u8; size_u32 as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn encode_artwork_data_url(bytes: &[u8]) -> String {
    if let Some((mime, encoded)) = resize_and_encode_artwork(bytes) {
        return format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&encoded));
    }
    format!("data:{};base64,{}", image_mime(bytes), base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn resize_and_encode_artwork(bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let resized = if w.max(h) > ARTWORK_MAX_PX {
        img.resize(ARTWORK_MAX_PX, ARTWORK_MAX_PX, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Vec::new();
    if has_meaningful_alpha(&resized) {
        resized.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
        Some(("image/png", out))
    } else {
        let rgb = image::DynamicImage::ImageRgb8(resized.to_rgb8());
        rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, ARTWORK_JPEG_QUALITY)).ok()?;
        Some(("image/jpeg", out))
    }
}

fn has_meaningful_alpha(img: &image::DynamicImage) -> bool {
    img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255)
}

/// MIME type from the image bytes. The stream's ContentType can't be trusted: for a file
/// without an extension (Spotifast's cover cache) Windows reports "image/jpeg,image/jpe,image/jpg",
/// and the commas break the data URL (issue #1).
fn image_mime(bytes: &[u8]) -> &'static str {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Jpeg) => "image/jpeg",
        Ok(image::ImageFormat::WebP) => "image/webp",
        Ok(image::ImageFormat::Gif) => "image/gif",
        Ok(image::ImageFormat::Bmp) => "image/bmp",
        _ => "image/png",
    }
}

/// Only emit when something visible changed or the user seeked.
fn changed(last: &Option<NowPlaying>, current: &Option<NowPlaying>, last_sent_at: SystemTime) -> bool {
    match (last, current) {
        (None, None) => false,
        (Some(a), Some(b)) => {
            if a.title != b.title || a.artist != b.artist || a.is_playing != b.is_playing
                || a.artwork != b.artwork || a.duration != b.duration || a.app_id != b.app_id
                || a.can_seek != b.can_seek
            {
                return true;
            }
            let elapsed = last_sent_at.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let expected = if a.is_playing { a.position + elapsed } else { a.position };
            (expected - b.position).abs() > SEEK_THRESHOLD
        }
        _ => true,
    }
}

/// WinRT times are 100 ns ticks.
fn ticks_to_secs(ticks: i64) -> f64 {
    ticks as f64 / 10_000_000.0
}

/// Now as FILETIME (100 ns ticks since 1601), matching `DateTime::UniversalTime`.
fn now_filetime() -> i64 {
    const EPOCH_DIFF_SECS: i64 = 11_644_473_600;
    let since_unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (since_unix.as_secs() as i64 + EPOCH_DIFF_SECS) * 10_000_000 + since_unix.subsec_nanos() as i64 / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_data_url(url: &str) -> (&str, Vec<u8>) {
        let (header, b64) = url.split_once(',').expect("valid data URL");
        let mime = header.strip_prefix("data:").and_then(|s| s.strip_suffix(";base64")).expect("valid header");
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).expect("valid base64");
        (mime, bytes)
    }

    #[test]
    fn artwork_resize_cap_alpha_fallback_and_fingerprint() {
        // 1. Large 1200x1200 opaque PNG -> downscaled to 128x128 JPEG.
        let large_png_img = image::RgbaImage::from_fn(1200, 1200, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
        });
        let mut large_png = Vec::new();
        image::DynamicImage::ImageRgba8(large_png_img)
            .write_to(&mut Cursor::new(&mut large_png), image::ImageFormat::Png)
            .unwrap();
        let url_png = encode_artwork_data_url(&large_png);
        let (mime_png, bytes_png) = decode_data_url(&url_png);
        assert_eq!(mime_png, "image/jpeg");
        let dec_png = image::load_from_memory(&bytes_png).unwrap();
        assert_eq!(dec_png.width().max(dec_png.height()), ARTWORK_MAX_PX);
        assert_eq!((dec_png.width(), dec_png.height()), (128, 128));

        // 2. Large 1200x800 JPEG -> downscaled keeping aspect ratio (128x85) JPEG.
        let large_jpg_img = image::RgbImage::from_fn(1200, 800, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 64])
        });
        let mut large_jpg = Vec::new();
        image::DynamicImage::ImageRgb8(large_jpg_img)
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut large_jpg, 90))
            .unwrap();
        let url_jpg = encode_artwork_data_url(&large_jpg);
        let (mime_jpg, bytes_jpg) = decode_data_url(&url_jpg);
        assert_eq!(mime_jpg, "image/jpeg");
        let dec_jpg = image::load_from_memory(&bytes_jpg).unwrap();
        assert!(dec_jpg.width().max(dec_jpg.height()) <= ARTWORK_MAX_PX);
        assert_eq!((dec_jpg.width(), dec_jpg.height()), (128, 85));

        // 3. Large PNG with meaningful alpha -> downscaled PNG.
        let alpha_img = image::RgbaImage::from_fn(1200, 1200, |x, y| {
            let a = if x < 100 && y < 100 { 0 } else { 255 };
            image::Rgba([200, 100, 50, a])
        });
        let mut alpha_png = Vec::new();
        image::DynamicImage::ImageRgba8(alpha_img)
            .write_to(&mut Cursor::new(&mut alpha_png), image::ImageFormat::Png)
            .unwrap();
        let url_alpha = encode_artwork_data_url(&alpha_png);
        let (mime_alpha, bytes_alpha) = decode_data_url(&url_alpha);
        assert_eq!(mime_alpha, "image/png");
        let dec_alpha = image::load_from_memory(&bytes_alpha).unwrap();
        assert_eq!((dec_alpha.width(), dec_alpha.height()), (128, 128));

        // 4. Already-small 64x48 image -> never upscaled.
        let small_img = image::RgbImage::from_pixel(64, 48, image::Rgb([10, 20, 30]));
        let mut small_jpg = Vec::new();
        image::DynamicImage::ImageRgb8(small_img)
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut small_jpg, 90))
            .unwrap();
        let url_small = encode_artwork_data_url(&small_jpg);
        let (mime_small, bytes_small) = decode_data_url(&url_small);
        assert_eq!(mime_small, "image/jpeg");
        let dec_small = image::load_from_memory(&bytes_small).unwrap();
        assert_eq!((dec_small.width(), dec_small.height()), (64, 48));

        // 5. Corrupt bytes -> fallback to original bytes and guessed MIME.
        let corrupt = b"\x89PNG\r\n\x1a\nnot_a_real_png";
        let url_corrupt = encode_artwork_data_url(corrupt);
        let (mime_corrupt, bytes_corrupt) = decode_data_url(&url_corrupt);
        assert_eq!(mime_corrupt, "image/png");
        assert_eq!(bytes_corrupt, corrupt);

        // 6. Fingerprint skips a second encode of identical bytes, re-encodes on change.
        let mut state = Artwork { key: "k".into(), since: Instant::now(), fingerprint: None, data: None };
        assert!(state.update_from_bytes(&large_jpg));
        let first = state.data.clone();
        assert!(first.is_some());
        assert!(!state.update_from_bytes(&large_jpg));
        assert_eq!(state.data, first);
        assert!(state.update_from_bytes(&small_jpg));
        assert_ne!(state.data, first);
    }

    #[test]
    fn thumbnail_size_is_capped() {
        assert_eq!(validate_thumbnail_size(0), None);
        assert_eq!(validate_thumbnail_size(MAX_THUMBNAIL_BYTES as u64), Some(MAX_THUMBNAIL_BYTES));
        assert_eq!(validate_thumbnail_size(MAX_THUMBNAIL_BYTES as u64 + 1), None);
        assert_eq!(validate_thumbnail_size(u64::MAX), None);
    }

    #[test]
    fn missing_thumbnail_retries_only_within_settle_window() {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(16, 16, image::Rgb([10, 20, 30])))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();

        let t0 = Instant::now();
        let mut state = Artwork { key: String::new(), since: t0, fingerprint: None, data: None };

        // Track 1 starts with no artwork: retries during ARTWORK_SETTLE, stops after it expires.
        let mut calls = 0;
        assert!(state.sync_thumbnail("app\u{1}t1\u{1}a1", t0, || {
            calls += 1;
            None
        }));
        assert_eq!(calls, 1);
        assert!(state.data.is_none());

        assert!(state.sync_thumbnail("app\u{1}t1\u{1}a1", t0 + Duration::from_secs(2), || {
            calls += 1;
            None
        }));
        assert_eq!(calls, 2);

        assert!(!state.sync_thumbnail("app\u{1}t1\u{1}a1", t0 + ARTWORK_SETTLE, || {
            calls += 1;
            Some(png.clone())
        }));
        assert_eq!(calls, 2);
        assert!(state.data.is_none());

        // Track 2 starts with no artwork, then receives late-arriving artwork within ARTWORK_SETTLE.
        let t1 = t0 + ARTWORK_SETTLE + Duration::from_secs(1);
        assert!(state.sync_thumbnail("app\u{1}t2\u{1}a2", t1, || {
            calls += 1;
            None
        }));
        assert_eq!(calls, 3);
        assert!(state.data.is_none());

        assert!(state.sync_thumbnail("app\u{1}t2\u{1}a2", t1 + Duration::from_secs(3), || {
            calls += 1;
            Some(png.clone())
        }));
        assert_eq!(calls, 4);
        assert!(state.data.is_some());

        // After ARTWORK_SETTLE, polling stops and cached artwork stays.
        assert!(!state.sync_thumbnail("app\u{1}t2\u{1}a2", t1 + ARTWORK_SETTLE, || {
            calls += 1;
            None
        }));
        assert_eq!(calls, 4);
        assert!(state.data.is_some());
    }
}
