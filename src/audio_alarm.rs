use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlarmSound {
    Chime,
    Bell,
    Digital,
    Radar,
    Marimba,
    Soft,
}

impl AlarmSound {
    pub const ALL: &'static [AlarmSound] = &[
        AlarmSound::Chime,
        AlarmSound::Bell,
        AlarmSound::Digital,
        AlarmSound::Radar,
        AlarmSound::Marimba,
        AlarmSound::Soft,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AlarmSound::Chime => "Gong",
            AlarmSound::Bell => "Bell",
            AlarmSound::Digital => "Digital alarm",
            AlarmSound::Radar => "Radar",
            AlarmSound::Marimba => "Marimba",
            AlarmSound::Soft => "Gentle",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            AlarmSound::Chime => "chime",
            AlarmSound::Bell => "bell",
            AlarmSound::Digital => "digital",
            AlarmSound::Radar => "radar",
            AlarmSound::Marimba => "marimba",
            AlarmSound::Soft => "soft",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "bell" => AlarmSound::Bell,
            "digital" => AlarmSound::Digital,
            "radar" => AlarmSound::Radar,
            "marimba" => AlarmSound::Marimba,
            "soft" => AlarmSound::Soft,
            _ => AlarmSound::Chime,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Wave {
    Sine,
    Square,
    Triangle,
}

#[derive(Clone, Copy)]
struct Note {
    freq: f32,
    at: f32,
    decay: f32,
    wave: Wave,
    partials: &'static [(f32, f32)],
    gain: f32,
}

struct Pattern {
    notes: &'static [Note],
    length: f32,
}

const BELL_PARTIALS: &[(f32, f32)] = &[(2.0, 0.5), (3.0, 0.25), (4.2, 0.18), (5.4, 0.1)];
const MARIMBA_PARTIALS: &[(f32, f32)] = &[(4.0, 0.15)];

const CHIME_NOTES: &[Note] = &[
    Note { freq: 880.0, at: 0.0, decay: 1.4, wave: Wave::Sine, partials: &[], gain: 1.0 },
    Note { freq: 1318.5, at: 0.16, decay: 1.4, wave: Wave::Sine, partials: &[], gain: 1.0 },
];
const BELL_NOTES: &[Note] = &[
    Note { freq: 660.0, at: 0.0, decay: 2.4, wave: Wave::Sine, partials: BELL_PARTIALS, gain: 1.0 },
];
const DIGITAL_NOTES: &[Note] = &[
    Note { freq: 2048.0, at: 0.0, decay: 0.09, wave: Wave::Square, partials: &[], gain: 0.35 },
    Note { freq: 2048.0, at: 0.14, decay: 0.09, wave: Wave::Square, partials: &[], gain: 0.35 },
    Note { freq: 2048.0, at: 0.28, decay: 0.09, wave: Wave::Square, partials: &[], gain: 0.35 },
    Note { freq: 2048.0, at: 0.42, decay: 0.09, wave: Wave::Square, partials: &[], gain: 0.35 },
];
const RADAR_NOTES: &[Note] = &[
    Note { freq: 1046.5, at: 0.0, decay: 0.16, wave: Wave::Triangle, partials: &[], gain: 0.8 },
    Note { freq: 1046.5 * 1.06, at: 0.12, decay: 0.16, wave: Wave::Triangle, partials: &[], gain: 0.8 },
    Note { freq: 1046.5 * 1.12, at: 0.24, decay: 0.16, wave: Wave::Triangle, partials: &[], gain: 0.8 },
    Note { freq: 1046.5 * 1.18, at: 0.36, decay: 0.16, wave: Wave::Triangle, partials: &[], gain: 0.8 },
];
const MARIMBA_NOTES: &[Note] = &[
    Note { freq: 523.25, at: 0.0, decay: 0.5, wave: Wave::Sine, partials: MARIMBA_PARTIALS, gain: 1.0 },
    Note { freq: 659.25, at: 0.15, decay: 0.5, wave: Wave::Sine, partials: MARIMBA_PARTIALS, gain: 1.0 },
    Note { freq: 783.99, at: 0.30, decay: 0.5, wave: Wave::Sine, partials: MARIMBA_PARTIALS, gain: 1.0 },
    Note { freq: 1046.5, at: 0.45, decay: 0.8, wave: Wave::Sine, partials: MARIMBA_PARTIALS, gain: 1.0 },
];
const SOFT_NOTES: &[Note] = &[
    Note { freq: 587.33, at: 0.0, decay: 1.8, wave: Wave::Sine, partials: &[], gain: 0.7 },
    Note { freq: 880.0, at: 0.5, decay: 2.2, wave: Wave::Sine, partials: &[], gain: 0.55 },
];

fn pattern_for(sound: AlarmSound) -> Pattern {
    match sound {
        AlarmSound::Chime => Pattern { notes: CHIME_NOTES, length: 1.8 },
        AlarmSound::Bell => Pattern { notes: BELL_NOTES, length: 1.6 },
        AlarmSound::Digital => Pattern { notes: DIGITAL_NOTES, length: 1.0 },
        AlarmSound::Radar => Pattern { notes: RADAR_NOTES, length: 1.1 },
        AlarmSound::Marimba => Pattern { notes: MARIMBA_NOTES, length: 1.5 },
        AlarmSound::Soft => Pattern { notes: SOFT_NOTES, length: 2.8 },
    }
}

const MAX_RING_S: f32 = 120.0;

struct ActiveAlarm {
    stop_flag: Arc<AtomicBool>,
}

static ACTIVE: OnceLock<Mutex<Option<ActiveAlarm>>> = OnceLock::new();
static RINGING: AtomicBool = AtomicBool::new(false);

fn active_slot() -> &'static Mutex<Option<ActiveAlarm>> {
    ACTIVE.get_or_init(|| Mutex::new(None))
}

pub fn play_alarm(sound: AlarmSound, volume: f32, duration_secs: i32) {
    stop_alarm();

    let stop_flag = Arc::new(AtomicBool::new(false));
    let flag_thread = Arc::clone(&stop_flag);
    RINGING.store(true, Ordering::Release);
    if let Ok(mut guard) = active_slot().lock() {
        *guard = Some(ActiveAlarm { stop_flag });
    }

    let vol = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.7 } * 0.5;
    std::thread::Builder::new()
        .name("notch-alarm".into())
        .spawn(move || {
            let pat = pattern_for(sound);
            let total = if duration_secs == 0 {
                pat.length
            } else if duration_secs < 0 {
                MAX_RING_S
            } else {
                duration_secs as f32
            };
            let repeats = (total / pat.length).floor().max(1.0) as usize;
            let max_decay = pat.notes.iter().map(|n| n.at + n.decay).fold(0.0_f32, f32::max);
            let total_dur = (repeats.saturating_sub(1) as f32) * pat.length + max_decay + 0.1;

            let host = cpal::default_host();
            let clear_if_current = || {
                if !flag_thread.load(Ordering::Acquire) {
                    RINGING.store(false, Ordering::Release);
                }
            };
            let Some(device) = host.default_output_device() else {
                clear_if_current();
                return;
            };
            let Ok(config) = device.default_output_config() else {
                clear_if_current();
                return;
            };
            let sr = config.sample_rate() as f64;
            if !sr.is_finite() || sr <= 0.0 {
                clear_if_current();
                return;
            }
            let channels = (config.channels() as usize).max(1);
            let mut sample_idx: u64 = 0;
            let mut fade_gain = 1.0_f32;
            let fade_step = 1.0 / ((sr as f32) * 0.12).max(1.0);
            let done = Arc::new(AtomicBool::new(false));
            let failed = Arc::new(AtomicBool::new(false));
            let cb_ticks = Arc::new(std::sync::atomic::AtomicU64::new(0));
            let done_cb = Arc::clone(&done);
            let flag_cb = Arc::clone(&flag_thread);
            let failed_cb = Arc::clone(&failed);
            let cb_ticks_cb = Arc::clone(&cb_ticks);

            let mut next_sample = move || -> f32 {
                let t = (sample_idx as f64 / sr) as f32;
                sample_idx = sample_idx.wrapping_add(1);
                if t >= total_dur {
                    done_cb.store(true, Ordering::Release);
                    return 0.0;
                }
                if flag_cb.load(Ordering::Acquire) {
                    fade_gain = (fade_gain - fade_step).max(0.0);
                    if fade_gain <= 0.0001 {
                        done_cb.store(true, Ordering::Release);
                        return 0.0;
                    }
                }
                let mut out = 0.0_f32;
                let r_start = ((t - max_decay).max(0.0) / pat.length).floor() as usize;
                let r_end = (t / pat.length).floor() as usize;
                for r in r_start..=r_end.min(repeats.saturating_sub(1)) {
                    let base_t = r as f32 * pat.length;
                    for n in pat.notes {
                        let dt = t - (base_t + n.at);
                        if dt < 0.0 || dt > n.decay + 0.02 {
                            continue;
                        }
                        let env = if dt < 0.008 {
                            dt / 0.008
                        } else {
                            let prog = ((dt - 0.008) / (n.decay - 0.008).max(0.001)).clamp(0.0, 1.0);
                            0.0001_f32.powf(prog)
                        };
                        let peak = 0.25 * n.gain;
                        let mut val = wave_sample(n.wave, n.freq * dt);
                        for &(mult, rel) in n.partials {
                            val += rel * wave_sample(n.wave, n.freq * mult * dt);
                        }
                        out += val * peak * env;
                    }
                }
                (out * vol * fade_gain).clamp(-1.0, 1.0)
            };

            let stream_res = match config.sample_format() {
                cpal::SampleFormat::F32 => {
                    let f = Arc::clone(&failed_cb);
                    let ticks = Arc::clone(&cb_ticks_cb);
                    device.build_output_stream(
                        config.into(),
                        move |data: &mut [f32], _| {
                            ticks.fetch_add(1, Ordering::Relaxed);
                            for frame in data.chunks_mut(channels) {
                                let s = next_sample();
                                for ch in frame.iter_mut() {
                                    *ch = s;
                                }
                            }
                        },
                        move |_| f.store(true, Ordering::Release),
                        None,
                    )
                }
                cpal::SampleFormat::I16 => {
                    let f = Arc::clone(&failed_cb);
                    let ticks = Arc::clone(&cb_ticks_cb);
                    device.build_output_stream(
                        config.into(),
                        move |data: &mut [i16], _| {
                            ticks.fetch_add(1, Ordering::Relaxed);
                            for frame in data.chunks_mut(channels) {
                                let s = (next_sample() * i16::MAX as f32) as i16;
                                for ch in frame.iter_mut() {
                                    *ch = s;
                                }
                            }
                        },
                        move |_| f.store(true, Ordering::Release),
                        None,
                    )
                }
                cpal::SampleFormat::U16 => {
                    let f = Arc::clone(&failed_cb);
                    let ticks = Arc::clone(&cb_ticks_cb);
                    device.build_output_stream(
                        config.into(),
                        move |data: &mut [u16], _| {
                            ticks.fetch_add(1, Ordering::Relaxed);
                            for frame in data.chunks_mut(channels) {
                                let s = ((next_sample() * 0.5 + 0.5) * u16::MAX as f32) as u16;
                                for ch in frame.iter_mut() {
                                    *ch = s;
                                }
                            }
                        },
                        move |_| f.store(true, Ordering::Release),
                        None,
                    )
                }
                _ => {
                    clear_if_current();
                    return;
                }
            };

            let Ok(stream) = stream_res else {
                clear_if_current();
                return;
            };
            if stream.play().is_err() {
                clear_if_current();
                return;
            }
            let mut last_ticks = cb_ticks.load(Ordering::Relaxed);
            let mut last_progress = std::time::Instant::now();
            while !done.load(Ordering::Acquire) && !failed.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(40));
                let t = cb_ticks.load(Ordering::Relaxed);
                if t != last_ticks {
                    last_ticks = t;
                    last_progress = std::time::Instant::now();
                } else if flag_thread.load(Ordering::Acquire) || last_progress.elapsed() > std::time::Duration::from_secs(3) {
                    break;
                }
            }
            drop(stream);
            clear_if_current();
        })
        .ok();
}

#[inline]
fn wave_sample(wave: Wave, cycles: f32) -> f32 {
    let phase = cycles.fract();
    match wave {
        Wave::Sine => (phase * TAU).sin(),
        Wave::Square => if phase < 0.5 { 1.0 } else { -1.0 },
        Wave::Triangle => {
            if phase < 0.25 {
                phase * 4.0
            } else if phase < 0.75 {
                2.0 - phase * 4.0
            } else {
                phase * 4.0 - 4.0
            }
        }
    }
}

pub fn stop_alarm() {
    if let Ok(mut guard) = active_slot().lock() {
        if let Some(a) = guard.take() {
            a.stop_flag.store(true, Ordering::Release);
        }
    }
    RINGING.store(false, Ordering::Release);
}

pub fn alarm_ringing() -> bool {
    RINGING.load(Ordering::Acquire)
}
