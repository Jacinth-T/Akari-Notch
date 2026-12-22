//! Opt-in performance & input diagnostics enabled only when `AKARI_PERF=1`.
//! Zero allocation, zero locks, and zero file I/O when unset.

use std::io::Write;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static ENABLED: OnceLock<bool> = OnceLock::new();
static STATE: OnceLock<Mutex<PerfState>> = OnceLock::new();
static EPOCH: OnceLock<Instant> = OnceLock::new();
static UI_TID: AtomicU32 = AtomicU32::new(0);
static HEARTBEAT_MS: AtomicU64 = AtomicU64::new(0);
static CURRENT_SECTION: AtomicUsize = AtomicUsize::new(0);
static SECTION_ENTER_MS: AtomicU64 = AtomicU64::new(0);
static WATCHDOG_STARTED: AtomicU32 = AtomicU32::new(0);

pub const SEC_IDLE: usize = 0;
pub const SEC_WND_PROC: usize = 1;
pub const SEC_DRAIN_EVENTS: usize = 2;
pub const SEC_RENDER: usize = 3;
pub const SEC_TICK: usize = 4;
pub const SEC_PERIODIC_TICK: usize = 5;
pub const SEC_INPUT_MOUSE: usize = 6;
pub const SEC_INPUT_KEY: usize = 7;
pub const SEC_MIXER_TOGGLE: usize = 8;
pub const SEC_MIXER_LIST: usize = 9;
pub const SEC_MIXER_SET: usize = 10;
pub const SEC_VOLUME_GET: usize = 11;
pub const SEC_VOLUME_SET: usize = 12;
pub const SEC_DRAW_NOTCH: usize = 13;
pub const SEC_SYNC_HIT_TEST: usize = 14;
pub const SEC_TIMER_PERIODIC: usize = 15;
pub const SEC_VSYNC_FRAME: usize = 16;
pub const SEC_ON_EVENT: usize = 17;
pub const SEC_HANDLE_ACTION: usize = 18;

pub fn section_name(tag: usize) -> &'static str {
    match tag {
        SEC_IDLE => "idle",
        SEC_WND_PROC => "wnd_proc",
        SEC_DRAIN_EVENTS => "drain_events",
        SEC_RENDER => "render",
        SEC_TICK => "tick",
        SEC_PERIODIC_TICK => "periodic_tick",
        SEC_INPUT_MOUSE => "input_mouse",
        SEC_INPUT_KEY => "input_key",
        SEC_MIXER_TOGGLE => "mixer_toggle",
        SEC_MIXER_LIST => "mixer_list",
        SEC_MIXER_SET => "mixer_set",
        SEC_VOLUME_GET => "volume_get",
        SEC_VOLUME_SET => "volume_set",
        SEC_DRAW_NOTCH => "draw_notch",
        SEC_SYNC_HIT_TEST => "sync_hit_test",
        SEC_TIMER_PERIODIC => "timer_periodic",
        SEC_VSYNC_FRAME => "vsync_frame",
        SEC_ON_EVENT => "on_event",
        SEC_HANDLE_ACTION => "handle_action",
        _ => "unknown",
    }
}

#[inline]
pub fn current_tid() -> u32 {
    unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
}

#[inline]
fn now_ms() -> u64 {
    EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

#[inline]
pub fn heartbeat() {
    if !enabled() {
        return;
    }
    HEARTBEAT_MS.store(now_ms(), Ordering::Release);
}

#[inline]
pub fn set_idle() {
    if !enabled() {
        return;
    }
    let ms = now_ms();
    HEARTBEAT_MS.store(ms, Ordering::Release);
    SECTION_ENTER_MS.store(ms, Ordering::Release);
    CURRENT_SECTION.store(SEC_IDLE, Ordering::Release);
}

pub struct SectionGuard {
    tag: usize,
    prev_tag: usize,
    prev_enter_ms: u64,
    enter_ms: u64,
    is_ui: bool,
}

impl Drop for SectionGuard {
    fn drop(&mut self) {
        let end_ms = now_ms();
        let dur = end_ms.saturating_sub(self.enter_ms);
        if self.is_ui {
            HEARTBEAT_MS.store(end_ms, Ordering::Release);
            SECTION_ENTER_MS.store(self.prev_enter_ms, Ordering::Release);
            CURRENT_SECTION.store(self.prev_tag, Ordering::Release);
        }
        if dur > 100 {
            let tid = current_tid();
            log(&format!(
                "SLOW_SECTION name={} dur={}ms tid={tid}",
                section_name(self.tag),
                dur
            ));
        }
    }
}

#[inline]
pub fn enter_section(tag: usize) -> Option<SectionGuard> {
    if !enabled() {
        return None;
    }
    let tid = current_tid();
    let is_ui = tid == UI_TID.load(Ordering::Acquire);
    let enter_ms = now_ms();
    let (prev_tag, prev_enter_ms) = if is_ui {
        let pt = CURRENT_SECTION.swap(tag, Ordering::AcqRel);
        let pe = SECTION_ENTER_MS.swap(enter_ms, Ordering::AcqRel);
        HEARTBEAT_MS.store(enter_ms, Ordering::Release);
        (pt, pe)
    } else {
        (SEC_IDLE, enter_ms)
    };
    Some(SectionGuard {
        tag,
        prev_tag,
        prev_enter_ms,
        enter_ms,
        is_ui,
    })
}

pub fn log_tid(msg: &str) {
    if !enabled() {
        return;
    }
    let tid = current_tid();
    log(&format!("tid={tid} {msg}"));
}

pub fn start_watchdog() {
    if !enabled() {
        return;
    }
    let ui_tid = current_tid();
    UI_TID.store(ui_tid, Ordering::Release);
    let ms = now_ms();
    HEARTBEAT_MS.store(ms, Ordering::Release);
    SECTION_ENTER_MS.store(ms, Ordering::Release);
    CURRENT_SECTION.store(SEC_IDLE, Ordering::Release);
    if WATCHDOG_STARTED.swap(1, Ordering::AcqRel) != 0 {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("notch-perf-wd".into())
        .spawn(move || {
            let wd_tid = current_tid();
            let mut last_report_ms = 0u64;
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let sec = CURRENT_SECTION.load(Ordering::Acquire);
                if sec == SEC_IDLE {
                    last_report_ms = 0;
                    continue;
                }
                let now = now_ms();
                let hb = HEARTBEAT_MS.load(Ordering::Acquire);
                let stalled = now.saturating_sub(hb);
                if stalled > 500 && (last_report_ms == 0 || now.saturating_sub(last_report_ms) >= 500) {
                    last_report_ms = now;
                    log(&format!(
                        "WATCHDOG_STALL section={} stalled={}ms ui_tid={ui_tid} wd_tid={wd_tid}",
                        section_name(sec),
                        stalled
                    ));
                }
            }
        });
}

#[inline]
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("AKARI_PERF").is_some_and(|v| v == "1"))
}

#[derive(Default, Clone, Copy)]
pub struct FrameCounts {
    pub brushes: u32,
    pub geoms: u32,
    pub shadows: u32,
    pub blurs: u32,
    pub layers: u32,
    pub clips: u32,
    pub text_layouts: u32,
}

struct FrameSample {
    interval_ms: f64,
    dt_ms: f64,
    draw_cpu_ms: f64,
    present_ms: f64,
    counts: FrameCounts,
}

struct PerfState {
    file: Option<std::fs::File>,
    started: Instant,
    window_start: Instant,
    last_frame_at: Option<Instant>,
    samples: Vec<FrameSample>,
    pending_counts: FrameCounts,
}

fn with_state<F: FnOnce(&mut PerfState)>(f: F) {
    if !enabled() {
        return;
    }
    let m = STATE.get_or_init(|| {
        let path = std::env::temp_dir().join("akari-perf.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok();
        let now = EPOCH.get_or_init(Instant::now);
        Mutex::new(PerfState {
            file,
            started: *now,
            window_start: Instant::now(),
            last_frame_at: None,
            samples: Vec::with_capacity(256),
            pending_counts: FrameCounts::default(),
        })
    });
    if let Ok(mut guard) = m.lock() {
        f(&mut guard);
    }
}

fn write_line(st: &mut PerfState, msg: &str) {
    let t_ms = st.started.elapsed().as_secs_f64() * 1000.0;
    if let Some(ref mut f) = st.file {
        let _ = writeln!(f, "[{t_ms:10.1}ms] {msg}");
        let _ = f.flush();
    }
}

pub fn log(msg: &str) {
    with_state(|st| write_line(st, msg));
}

pub fn reset_counts() {
    if !enabled() {
        return;
    }
    with_state(|st| st.pending_counts = FrameCounts::default());
}

pub fn inc_brush() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.brushes = st.pending_counts.brushes.saturating_add(1));
}
pub fn inc_geom() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.geoms = st.pending_counts.geoms.saturating_add(1));
}
pub fn inc_shadow() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.shadows = st.pending_counts.shadows.saturating_add(1));
}
pub fn inc_blur() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.blurs = st.pending_counts.blurs.saturating_add(1));
}
pub fn inc_layer() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.layers = st.pending_counts.layers.saturating_add(1));
}
pub fn inc_clip() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.clips = st.pending_counts.clips.saturating_add(1));
}
pub fn inc_text_layout() {
    if !enabled() { return; }
    with_state(|st| st.pending_counts.text_layouts = st.pending_counts.text_layouts.saturating_add(1));
}

pub fn record_frame(dt_secs: f32, draw_cpu_ms: f64, present_ms: f64) {
    with_state(|st| {
        let now = Instant::now();
        let interval_ms = st
            .last_frame_at
            .map(|prev| now.duration_since(prev).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        st.last_frame_at = Some(now);
        let counts = st.pending_counts;
        st.pending_counts = FrameCounts::default();
        st.samples.push(FrameSample {
            interval_ms,
            dt_ms: dt_secs as f64 * 1000.0,
            draw_cpu_ms,
            present_ms,
            counts,
        });
        if st.window_start.elapsed() >= Duration::from_secs(2) {
            flush_window(st, now);
        }
    });
}

pub fn maybe_flush_window() {
    with_state(|st| {
        if st.window_start.elapsed() >= Duration::from_secs(2) {
            let now = Instant::now();
            flush_window(st, now);
        }
    });
}

fn flush_window(st: &mut PerfState, now: Instant) {
    let n = st.samples.len();
    st.window_start = now;
    if n == 0 {
        write_line(st, "PERF frames=0");
        return;
    }
    let mut intervals: Vec<f64> = st
        .samples
        .iter()
        .map(|s| s.interval_ms)
        .filter(|&v| v > 0.0)
        .collect();
    intervals.sort_by(|a, b| a.total_cmp(b));
    let avg_int = if intervals.is_empty() {
        0.0
    } else {
        intervals.iter().sum::<f64>() / intervals.len() as f64
    };
    let p95_int = if intervals.is_empty() {
        0.0
    } else {
        let idx = ((intervals.len() as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(intervals.len().saturating_sub(1));
        intervals.get(idx).copied().unwrap_or(0.0)
    };
    let max_int = intervals.last().copied().unwrap_or(0.0);
    let over_20 = intervals.iter().filter(|&&v| v > 20.0).count();
    let over_25 = intervals.iter().filter(|&&v| v > 25.0).count();
    let avg_dt = st.samples.iter().map(|s| s.dt_ms).sum::<f64>() / n as f64;
    let avg_draw = st.samples.iter().map(|s| s.draw_cpu_ms).sum::<f64>() / n as f64;
    let avg_pres = st.samples.iter().map(|s| s.present_ms).sum::<f64>() / n as f64;
    let nf = n as f64;
    let avg_sh = st.samples.iter().map(|s| s.counts.shadows as f64).sum::<f64>() / nf;
    let avg_bl = st.samples.iter().map(|s| s.counts.blurs as f64).sum::<f64>() / nf;
    let avg_ly = st.samples.iter().map(|s| s.counts.layers as f64).sum::<f64>() / nf;
    let avg_cl = st.samples.iter().map(|s| s.counts.clips as f64).sum::<f64>() / nf;
    let avg_tx = st.samples.iter().map(|s| s.counts.text_layouts as f64).sum::<f64>() / nf;
    let avg_br = st.samples.iter().map(|s| s.counts.brushes as f64).sum::<f64>() / nf;
    let avg_ge = st.samples.iter().map(|s| s.counts.geoms as f64).sum::<f64>() / nf;
    write_line(
        st,
        &format!(
            "PERF frames={n} int_avg={avg_int:.2}ms int_p95={p95_int:.2}ms int_max={max_int:.2}ms dt_avg={avg_dt:.2}ms draw_avg={avg_draw:.2}ms present_avg={avg_pres:.2}ms over20={over_20} over25={over_25} counts(sh={avg_sh:.1} bl={avg_bl:.1} ly={avg_ly:.1} cl={avg_cl:.1} tx={avg_tx:.1} br={avg_br:.1} ge={avg_ge:.1})"
        ),
    );
    st.samples.clear();
}
