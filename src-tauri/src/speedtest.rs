//! On-demand internet speed test against Cloudflare's public speed test endpoints:
//! - Download: `GET https://speed.cloudflare.com/__down?bytes=<N>`
//! - Upload:   `POST https://speed.cloudflare.com/__up` (raw binary body)
//!
//! Verified from Cloudflare's official repositories:
//! - `cloudflare/speedtest` (`downloadApiUrl` / `uploadApiUrl` defaults and ramping `bytes` sizes)
//! - `cloudflare/worker-speedtest-template` (`GET /down?bytes=N`, `POST /up` discarding body)
//!
//! Strict safety bounds:
//! - Runs only on explicit button press (`speed_test_start`), never automatically.
//! - Per-phase time cap: 10 s download, 10 s upload.
//! - Per-phase byte cap: 50 MB (50_000_000 B) download, 25 MB (25_000_000 B) upload.
//! - Immediate cancellation via `tokio::sync::watch` + `tokio::select!`.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::watch;

const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";

const PHASE_MAX_DURATION: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

const DOWNLOAD_MAX_BYTES: u64 = 50_000_000;
const UPLOAD_MAX_BYTES: u64 = 25_000_000;
const DOWNLOAD_CHUNKS: &[u64] = &[1_000_000, 4_000_000, 10_000_000, 10_000_000, 10_000_000, 15_000_000];
const UPLOAD_MIN_CHUNK: u64 = 250_000;
const UPLOAD_MAX_CHUNK: u64 = 4_000_000;

const MAX_PENDING_CANCELS: usize = 32;

#[derive(Default)]
pub struct SpeedTestState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    active: Option<(String, watch::Sender<bool>)>,
    /// Handles a cancel arriving just before `speed_test_start` registers its id.
    cancelled_ids: HashSet<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTestProgress {
    id: String,
    /// "download" | "upload" | "done" | "cancelled" | "error"
    phase: &'static str,
    download_mbps: Option<f64>,
    upload_mbps: Option<f64>,
    download_bytes: u64,
    upload_bytes: u64,
    download_max_bytes: u64,
    upload_max_bytes: u64,
    /// 0.0..=1.0 within the current phase (or 1.0 when done).
    progress: f64,
    error: Option<String>,
}

#[tauri::command]
pub async fn speed_test_start(id: String, app: AppHandle, state: State<'_, SpeedTestState>) -> Result<(), String> {
    let (tx, mut rx) = watch::channel(false);
    let already_cancelled = {
        let mut inner = state.inner.lock().unwrap();
        if let Some((_, prev)) = inner.active.take() {
            let _ = prev.send(true);
        }
        if inner.cancelled_ids.remove(&id) {
            true
        } else {
            inner.active = Some((id.clone(), tx));
            false
        }
    };

    if already_cancelled {
        return Ok(());
    }

    let result = run_speed_test(&id, &mut rx, |payload| {
        let _ = app.emit("speedtest://progress", payload);
    })
    .await;

    let mut inner = state.inner.lock().unwrap();
    if inner.active.as_ref().is_some_and(|(active_id, _)| active_id == &id) {
        inner.active = None;
    }
    inner.cancelled_ids.remove(&id);

    result
}

#[tauri::command]
pub fn speed_test_cancel(id: Option<String>, state: State<'_, SpeedTestState>) {
    let mut inner = state.inner.lock().unwrap();
    match id {
        Some(target) => {
            if inner.active.as_ref().is_some_and(|(active_id, _)| active_id == &target) {
                if let Some((_, tx)) = inner.active.take() {
                    let _ = tx.send(true);
                }
            } else {
                if inner.cancelled_ids.len() >= MAX_PENDING_CANCELS {
                    inner.cancelled_ids.clear();
                }
                inner.cancelled_ids.insert(target);
            }
        }
        None => {
            if let Some((_, tx)) = inner.active.take() {
                let _ = tx.send(true);
            }
        }
    }
}

enum Step<T> {
    Done(T),
    Cancelled,
    TimedOut,
}

async fn run_cancellable<F, T>(rx: &mut watch::Receiver<bool>, deadline: tokio::time::Instant, fut: F) -> Step<T>
where
    F: std::future::Future<Output = T>,
{
    if *rx.borrow() {
        return Step::Cancelled;
    }
    tokio::select! {
        biased;
        _ = wait_cancelled(rx) => Step::Cancelled,
        _ = tokio::time::sleep_until(deadline) => Step::TimedOut,
        out = fut => Step::Done(out),
    }
}

async fn wait_cancelled(rx: &mut watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            return;
        }
    }
}

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(concat!("AkariNotch/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {}", short(&e.to_string())))
}

fn snapshot(
    id: &str,
    phase: &'static str,
    download_mbps: Option<f64>,
    upload_mbps: Option<f64>,
    download_bytes: u64,
    upload_bytes: u64,
    progress: f64,
    error: Option<String>,
) -> SpeedTestProgress {
    SpeedTestProgress {
        id: id.to_string(),
        phase,
        download_mbps,
        upload_mbps,
        download_bytes,
        upload_bytes,
        download_max_bytes: DOWNLOAD_MAX_BYTES,
        upload_max_bytes: UPLOAD_MAX_BYTES,
        progress: progress.clamp(0.0, 1.0),
        error,
    }
}

async fn run_speed_test(id: &str, rx: &mut watch::Receiver<bool>, mut on_progress: impl FnMut(SpeedTestProgress)) -> Result<(), String> {
    let client = match build_client() {
        Ok(c) => c,
        Err(err) => {
            on_progress(snapshot(id, "error", None, None, 0, 0, 0.0, Some(err.clone())));
            return Err(err);
        }
    };

    on_progress(snapshot(id, "download", None, None, 0, 0, 0.0, None));
    let (dl_mbps, dl_bytes) = match run_download(&client, id, rx, &mut on_progress).await {
        PhaseOutcome::Ok(mbps, bytes) => (Some(mbps), bytes),
        PhaseOutcome::Cancelled(bytes) => {
            on_progress(snapshot(id, "cancelled", None, None, bytes, 0, 0.0, None));
            return Ok(());
        }
        PhaseOutcome::Err(err, bytes) => {
            on_progress(snapshot(id, "error", None, None, bytes, 0, 0.0, Some(err.clone())));
            return Err(err);
        }
    };

    on_progress(snapshot(id, "upload", dl_mbps, None, dl_bytes, 0, 0.0, None));
    let (ul_mbps, ul_bytes) = match run_upload(&client, id, dl_mbps, dl_bytes, rx, &mut on_progress).await {
        PhaseOutcome::Ok(mbps, bytes) => (Some(mbps), bytes),
        PhaseOutcome::Cancelled(bytes) => {
            on_progress(snapshot(id, "cancelled", dl_mbps, None, dl_bytes, bytes, 0.0, None));
            return Ok(());
        }
        PhaseOutcome::Err(err, bytes) => {
            on_progress(snapshot(id, "error", dl_mbps, None, dl_bytes, bytes, 0.0, Some(err.clone())));
            return Err(err);
        }
    };

    on_progress(snapshot(id, "done", dl_mbps, ul_mbps, dl_bytes, ul_bytes, 1.0, None));
    Ok(())
}

enum PhaseOutcome {
    Ok(f64, u64),
    Cancelled(u64),
    Err(String, u64),
}

async fn run_download(
    client: &reqwest::Client,
    id: &str,
    rx: &mut watch::Receiver<bool>,
    on_progress: &mut impl FnMut(SpeedTestProgress),
) -> PhaseOutcome {
    let phase_start = Instant::now();
    let deadline = tokio::time::Instant::from_std(phase_start + PHASE_MAX_DURATION);
    let mut total_bytes = 0u64;
    let mut transfer_time = Duration::ZERO;
    let mut last_emit = Instant::now() - PROGRESS_EVERY;

    for &planned in DOWNLOAD_CHUNKS {
        if *rx.borrow() {
            return PhaseOutcome::Cancelled(total_bytes);
        }
        let remaining_bytes = DOWNLOAD_MAX_BYTES.saturating_sub(total_bytes);
        let req_bytes = capped_chunk_len(planned, remaining_bytes);
        if req_bytes == 0 || Instant::now() >= phase_start + PHASE_MAX_DURATION {
            break;
        }

        let url = format!("{DOWNLOAD_URL}?bytes={req_bytes}");
        let sent = run_cancellable(rx, deadline, client.get(url).send()).await;
        let mut res = match sent {
            Step::Cancelled => return PhaseOutcome::Cancelled(total_bytes),
            Step::TimedOut => break,
            Step::Done(Ok(res)) => res,
            Step::Done(Err(e)) => {
                if total_bytes > 0 {
                    break;
                }
                return PhaseOutcome::Err(format!("Download failed: {}", short(&e.to_string())), total_bytes);
            }
        };

        if !res.status().is_success() {
            let err = http_status_error("Download", res.status().as_u16());
            return if total_bytes > 0 {
                PhaseOutcome::Ok(mbps(total_bytes, transfer_time).unwrap_or(0.0), total_bytes)
            } else {
                PhaseOutcome::Err(err, total_bytes)
            };
        }

        // Measure transfer duration after response headers arrive so DNS/TLS setup
        // does not distort short high-speed downloads.
        let req_transfer_start = Instant::now();
        let mut req_bytes_read = 0u64;
        let mut timed_out = false;

        loop {
            let next = run_cancellable(rx, deadline, res.chunk()).await;
            match next {
                Step::Cancelled => return PhaseOutcome::Cancelled(total_bytes),
                Step::TimedOut => {
                    timed_out = true;
                    break;
                }
                Step::Done(Ok(Some(chunk))) => {
                    let allowed = DOWNLOAD_MAX_BYTES.saturating_sub(total_bytes);
                    let take = (chunk.len() as u64).min(allowed);
                    total_bytes += take;
                    req_bytes_read += take;

                    let elapsed_transfer = transfer_time + req_transfer_start.elapsed();
                    if last_emit.elapsed() >= PROGRESS_EVERY || total_bytes >= DOWNLOAD_MAX_BYTES {
                        last_emit = Instant::now();
                        let prog = phase_progress(total_bytes, DOWNLOAD_MAX_BYTES, phase_start.elapsed(), PHASE_MAX_DURATION);
                        on_progress(snapshot(id, "download", mbps(total_bytes, elapsed_transfer), None, total_bytes, 0, prog, None));
                    }
                    if total_bytes >= DOWNLOAD_MAX_BYTES {
                        break;
                    }
                }
                Step::Done(Ok(None)) => break,
                Step::Done(Err(e)) => {
                    if total_bytes > 0 {
                        timed_out = true;
                        break;
                    }
                    return PhaseOutcome::Err(format!("Download failed: {}", short(&e.to_string())), total_bytes);
                }
            }
        }

        if req_bytes_read > 0 {
            transfer_time += req_transfer_start.elapsed();
        }
        if timed_out || total_bytes >= DOWNLOAD_MAX_BYTES {
            break;
        }
    }

    match mbps(total_bytes, transfer_time) {
        Some(rate) => {
            on_progress(snapshot(id, "download", Some(rate), None, total_bytes, 0, 1.0, None));
            PhaseOutcome::Ok(rate, total_bytes)
        }
        None => PhaseOutcome::Err("Download timed out before receiving data".into(), total_bytes),
    }
}

async fn run_upload(
    client: &reqwest::Client,
    id: &str,
    dl_mbps: Option<f64>,
    dl_bytes: u64,
    rx: &mut watch::Receiver<bool>,
    on_progress: &mut impl FnMut(SpeedTestProgress),
) -> PhaseOutcome {
    let phase_start = Instant::now();
    let deadline = tokio::time::Instant::from_std(phase_start + PHASE_MAX_DURATION);
    let mut total_bytes = 0u64;
    let mut transfer_time = Duration::ZERO;
    let mut last_rate: Option<f64> = None;

    while total_bytes < UPLOAD_MAX_BYTES && Instant::now() < phase_start + PHASE_MAX_DURATION {
        if *rx.borrow() {
            return PhaseOutcome::Cancelled(total_bytes);
        }
        let remaining = UPLOAD_MAX_BYTES.saturating_sub(total_bytes);
        let chunk_len = next_upload_chunk(last_rate, remaining);
        if chunk_len == 0 {
            break;
        }

        let payload = vec![0u8; chunk_len as usize];
        let req_start = Instant::now();
        let sent = run_cancellable(
            rx,
            deadline,
            client.post(UPLOAD_URL).header(reqwest::header::CONTENT_TYPE, "application/octet-stream").body(payload).send(),
        )
        .await;

        let res = match sent {
            Step::Cancelled => return PhaseOutcome::Cancelled(total_bytes),
            Step::TimedOut => break,
            Step::Done(Ok(res)) => res,
            Step::Done(Err(e)) => {
                if total_bytes > 0 {
                    break;
                }
                return PhaseOutcome::Err(format!("Upload failed: {}", short(&e.to_string())), total_bytes);
            }
        };

        if !res.status().is_success() {
            let err = http_status_error("Upload", res.status().as_u16());
            return if total_bytes > 0 {
                PhaseOutcome::Ok(mbps(total_bytes, transfer_time).unwrap_or(0.0), total_bytes)
            } else {
                PhaseOutcome::Err(err, total_bytes)
            };
        }

        let req_elapsed = req_start.elapsed();
        total_bytes += chunk_len;
        transfer_time += req_elapsed;
        last_rate = mbps(chunk_len, req_elapsed);

        let prog = phase_progress(total_bytes, UPLOAD_MAX_BYTES, phase_start.elapsed(), PHASE_MAX_DURATION);
        on_progress(snapshot(id, "upload", dl_mbps, mbps(total_bytes, transfer_time), dl_bytes, total_bytes, prog, None));
    }

    match mbps(total_bytes, transfer_time) {
        Some(rate) => {
            on_progress(snapshot(id, "upload", dl_mbps, Some(rate), dl_bytes, total_bytes, 1.0, None));
            PhaseOutcome::Ok(rate, total_bytes)
        }
        None => PhaseOutcome::Err("Upload timed out before completing a chunk".into(), total_bytes),
    }
}

fn capped_chunk_len(planned: u64, remaining: u64) -> u64 {
    planned.min(remaining)
}

/// Picks the next upload chunk size targeting ~1.2 s per POST while respecting caps.
fn next_upload_chunk(last_mbps: Option<f64>, remaining: u64) -> u64 {
    let target = match last_mbps {
        Some(rate) if rate.is_finite() && rate > 0.0 => ((rate * 1_000_000.0 / 8.0) * 1.2) as u64,
        _ => UPLOAD_MIN_CHUNK,
    };
    target.clamp(UPLOAD_MIN_CHUNK, UPLOAD_MAX_CHUNK).min(remaining)
}

/// Computes decimal SI Mbps (bits per second / 1_000_000).
fn mbps(bytes: u64, elapsed: Duration) -> Option<f64> {
    let secs = elapsed.as_secs_f64();
    if bytes == 0 || secs <= 0.0 || !secs.is_finite() {
        return None;
    }
    Some((bytes as f64 * 8.0) / (secs * 1_000_000.0))
}

fn phase_progress(bytes: u64, max_bytes: u64, elapsed: Duration, max_duration: Duration) -> f64 {
    let by_bytes = if max_bytes > 0 { bytes as f64 / max_bytes as f64 } else { 0.0 };
    let by_time = if !max_duration.is_zero() { elapsed.as_secs_f64() / max_duration.as_secs_f64() } else { 0.0 };
    by_bytes.max(by_time).clamp(0.0, 1.0)
}

fn http_status_error(phase: &str, status: u16) -> String {
    match status {
        403 => format!("{phase} blocked by Cloudflare (HTTP 403)"),
        429 => format!("{phase} rate-limited by Cloudflare (HTTP 429)"),
        _ => format!("{phase} failed (HTTP {status})"),
    }
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() > 140 { format!("{}…", s.chars().take(140).collect::<String>()) } else { s.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbps_computes_decimal_megabits_and_guards_zero() {
        assert_eq!(mbps(0, Duration::from_secs(1)), None);
        assert_eq!(mbps(1_000_000, Duration::ZERO), None);
        let rate = mbps(12_500_000, Duration::from_secs(1)).unwrap();
        assert!((rate - 100.0).abs() < 1e-6);
    }

    #[test]
    fn upload_chunk_scales_within_bounds_and_remaining_cap() {
        assert_eq!(next_upload_chunk(None, UPLOAD_MAX_BYTES), UPLOAD_MIN_CHUNK);
        assert_eq!(next_upload_chunk(Some(1.0), UPLOAD_MAX_BYTES), UPLOAD_MIN_CHUNK);
        assert_eq!(next_upload_chunk(Some(10.0), UPLOAD_MAX_BYTES), 1_500_000);
        assert_eq!(next_upload_chunk(Some(500.0), UPLOAD_MAX_BYTES), UPLOAD_MAX_CHUNK);
        assert_eq!(next_upload_chunk(Some(500.0), 120_000), 120_000);
        assert_eq!(next_upload_chunk(Some(f64::NAN), UPLOAD_MAX_BYTES), UPLOAD_MIN_CHUNK);
    }

    #[test]
    fn phase_progress_uses_higher_of_byte_or_time_ratio() {
        assert!((phase_progress(25_000_000, 50_000_000, Duration::from_secs(2), Duration::from_secs(10)) - 0.5).abs() < 1e-6);
        assert!((phase_progress(5_000_000, 50_000_000, Duration::from_secs(8), Duration::from_secs(10)) - 0.8).abs() < 1e-6);
        assert_eq!(phase_progress(99_000_000, 50_000_000, Duration::from_secs(20), Duration::from_secs(10)), 1.0);
    }

    #[test]
    fn capped_chunk_and_http_error_messages() {
        assert_eq!(capped_chunk_len(15_000_000, 3_500_000), 3_500_000);
        assert_eq!(capped_chunk_len(1_000_000, 0), 0);
        assert_eq!(http_status_error("Download", 403), "Download blocked by Cloudflare (HTTP 403)");
        assert_eq!(http_status_error("Upload", 429), "Upload rate-limited by Cloudflare (HTTP 429)");
        assert_eq!(http_status_error("Download", 502), "Download failed (HTTP 502)");
    }
}
