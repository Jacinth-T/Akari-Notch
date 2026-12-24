//! System stats for the Hardware tool: CPU, RAM, GPU (load + VRAM), ping.
//! Polled ~1×/s while shown (Hardware tool open, gaming mode); in the background every
//! 3 s with CPU and RAM only (`full = false`).
//!
//! - GPU load: performance counter "GPU Engine(*)", filtered to the selected
//!   adapter's LUID, summed per engine across processes, clamped to 100%, max
//!   across all engines (matching Task Manager).
//! - VRAM: "GPU Adapter Memory(*)\Dedicated Usage" filtered to that LUID + total
//!   dedicated VRAM from DXGI.
//! - Ping: ICMP echo to 1.1.1.1 on its own thread (every 2 s, only while polled).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::System;
use tauri::State;
use windows::core::w;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY,
};

/// 1.1.1.1 in network byte order.
const PING_TARGET: u32 = u32::from_le_bytes([1, 1, 1, 1]);
const PING_EVERY: Duration = Duration::from_secs(2);
/// The ping thread pauses after this long without a poll.
const PING_IDLE: Duration = Duration::from_secs(5);
/// "No ping" (timeout / offline).
const NO_PING: u64 = u64::MAX;

pub struct SystemState(Mutex<Probe>);

struct Probe {
    sys: System,
    gpu: Option<Gpu>,
    gpu_name: Option<String>,
    gpu_total: u64,
    ping: Arc<Ping>,
}

struct Ping {
    ms: AtomicU64,
    /// Last poll (ms since start); decides whether the thread pings.
    wanted_at: Mutex<Instant>,
}

/// PDH query for GPU load and VRAM, scoped to the displayed adapter's LUID when available.
struct Gpu {
    query: PDH_HQUERY,
    util: PDH_HCOUNTER,
    mem: PDH_HCOUNTER,
    luid: Option<(u32, u32)>,
}

// PDH handles are pointers; only touch them under the mutex.
unsafe impl Send for Gpu {}

impl Default for SystemState {
    fn default() -> Self {
        let (gpu_name, gpu_total, gpu_luid) = match adapter() {
            Some((name, vram, luid)) => (Some(name), vram, Some((luid.HighPart as u32, luid.LowPart))),
            None => (None, 0, None),
        };
        let ping = Arc::new(Ping { ms: AtomicU64::new(NO_PING), wanted_at: Mutex::new(Instant::now() - PING_IDLE) });
        spawn_ping(ping.clone());
        Self(Mutex::new(Probe { sys: System::new(), gpu: Gpu::open(gpu_luid), gpu_name, gpu_total, ping }))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    cpu: f32,
    cpu_name: String,
    mem_used: u64,
    mem_total: u64,
    /// None if the GPU counters are missing.
    gpu: Option<f64>,
    gpu_name: Option<String>,
    gpu_mem_used: u64,
    gpu_mem_total: u64,
    /// Milliseconds; None = no reply.
    ping: Option<u64>,
}

#[tauri::command]
pub fn system_stats(full: bool, state: State<'_, SystemState>) -> Stats {
    let mut p = state.0.lock().unwrap();
    p.sys.refresh_cpu_usage();
    p.sys.refresh_memory();
    if p.sys.cpus().is_empty() || p.sys.cpus()[0].brand().is_empty() {
        p.sys.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
    }
    // Background (notch closed): CPU and RAM only. The GPU counters walk every process's
    // engines and the ping goes over the network, so both only run while shown.
    if full {
        *p.ping.wanted_at.lock().unwrap() = Instant::now();
    }

    let (gpu, gpu_mem_used) = if full { p.gpu.as_ref().map(Gpu::read).unwrap_or((None, 0)) } else { (None, 0) };
    let ping = if full { p.ping.ms.load(Ordering::Relaxed) } else { NO_PING };
    Stats {
        cpu: p.sys.global_cpu_usage(),
        cpu_name: p.sys.cpus().first().map(|c| clean_name(c.brand())).unwrap_or_default(),
        mem_used: p.sys.used_memory(),
        mem_total: p.sys.total_memory(),
        gpu,
        gpu_name: p.gpu_name.clone(),
        gpu_mem_used,
        gpu_mem_total: p.gpu_total,
        ping: (ping != NO_PING).then_some(ping),
    }
}

impl Gpu {
    fn open(luid: Option<(u32, u32)>) -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut util = PDH_HCOUNTER::default();
            let mut mem = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut util) != 0 {
                return None;
            }
            let _ = PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut mem);
            // Load is a rate and needs two samples; this is the first.
            PdhCollectQueryData(query);
            Some(Self { query, util, mem, luid })
        }
    }

    /// (load %, used VRAM in bytes)
    fn read(&self) -> (Option<f64>, u64) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (None, 0);
            }
        }
        let util = read_counter(self.util).map(|items| aggregate_util(&items, self.luid));
        let mem = read_counter(self.mem).map(|items| aggregate_mem(&items, self.luid)).unwrap_or(0);
        (util, mem)
    }
}

fn read_counter(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    unsafe {
        let (mut size, mut count) = (0u32, 0u32);
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if size == 0 {
            return None;
        }
        // Buffer aligned as u64; holds the items followed by the instance names.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
            return None;
        }
        let slice = std::slice::from_raw_parts(items, count as usize);
        let out = slice
            .iter()
            .filter(|i| i.FmtValue.CStatus == 0 && !i.szName.is_null())
            .filter_map(|i| {
                let v = i.FmtValue.Anonymous.doubleValue;
                v.is_finite().then(|| (String::from_utf16_lossy(i.szName.as_wide()), v))
            })
            .collect();
        Some(out)
    }
}

/// Extracts `(high, low)` from a PDH instance name containing `luid_0x<hex>_0x<hex>`.
/// Windows `LUID` places `HighPart` first and `LowPart` second.
fn parse_luid(name: &str) -> Option<(u32, u32)> {
    let rest = if let Some(r) = name.strip_prefix("luid_0x").or_else(|| name.strip_prefix("luid_0X")) {
        r
    } else if let Some(i) = name.find("_luid_0x").or_else(|| name.find("_luid_0X")) {
        &name[i + "_luid_0x".len()..]
    } else {
        return None;
    };
    let mut parts = rest.split('_');
    let high_hex = parts.next()?;
    if high_hex.is_empty() {
        return None;
    }
    let high = u32::from_str_radix(high_hex, 16).ok()?;
    let low_str = parts.next()?;
    let low_hex = low_str.strip_prefix("0x").or_else(|| low_str.strip_prefix("0X"))?;
    if low_hex.is_empty() {
        return None;
    }
    let low = u32::from_str_radix(low_hex, 16).ok()?;
    Some((high, low))
}

/// Extracts the `eng_N_engtype_X` suffix used to group GPU Engine instances by engine.
fn engine_key(name: &str) -> &str {
    if name.starts_with("eng_") {
        name
    } else if let Some(i) = name.find("_eng_") {
        &name[i + 1..]
    } else {
        name
    }
}

/// Computes GPU utilization for `target_luid` by summing across processes per engine,
/// clamping each engine to 100%, and taking the busiest engine. Falls back to summing
/// `engtype_3D` instances across all adapters if no instance matches `target_luid`.
fn aggregate_util(items: &[(String, f64)], target_luid: Option<(u32, u32)>) -> f64 {
    if let Some(target) = target_luid {
        let mut engines: HashMap<&str, f64> = HashMap::new();
        for (name, v) in items {
            if !v.is_finite() || parse_luid(name) != Some(target) {
                continue;
            }
            *engines.entry(engine_key(name)).or_insert(0.0) += v.max(0.0);
        }
        if !engines.is_empty() {
            return engines.into_values().map(|v| v.clamp(0.0, 100.0)).fold(0.0_f64, f64::max);
        }
    }
    items
        .iter()
        .filter(|(n, v)| v.is_finite() && n.ends_with("engtype_3D"))
        .map(|(_, v)| v.max(0.0))
        .sum::<f64>()
        .min(100.0)
}

/// Sums dedicated VRAM usage for `target_luid`, falling back to summing all adapters
/// if no instance matches `target_luid`.
fn aggregate_mem(items: &[(String, f64)], target_luid: Option<(u32, u32)>) -> u64 {
    if let Some(target) = target_luid {
        let mut matched = false;
        let mut sum = 0.0_f64;
        for (name, v) in items {
            if v.is_finite() && parse_luid(name) == Some(target) {
                matched = true;
                sum += v.max(0.0);
            }
        }
        if matched {
            return sum as u64;
        }
    }
    items.iter().filter(|(_, v)| v.is_finite()).map(|(_, v)| v.max(0.0)).sum::<f64>() as u64
}

/// Name, dedicated VRAM, and LUID of the strongest real GPU (most dedicated VRAM).
fn adapter() -> Option<(String, u64, LUID)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut best: Option<(String, u64, LUID)> = None;
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let vram = desc.DedicatedVideoMemory as u64;
            if best.as_ref().is_none_or(|(_, b, _)| vram > *b) {
                let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
                best = Some((clean_name(&String::from_utf16_lossy(&desc.Description[..len])), vram, desc.AdapterLuid));
            }
        }
        best
    }
}

/// "NVIDIA GeForce RTX 4070 Ti" → "GeForce RTX 4070 Ti"; strips "(R)", "(TM)", "CPU @ …".
fn clean_name(name: &str) -> String {
    let mut s = name.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    if let Some(i) = s.find(" @ ") {
        s.truncate(i);
    }
    for prefix in ["NVIDIA ", "AMD ", "Intel "] {
        if s.starts_with(prefix) && s.len() > prefix.len() + 6 {
            s = s[prefix.len()..].to_string();
        }
    }
    s.replace(" CPU", "").replace("  ", " ").replace(" Processor", "").trim().to_string()
}

fn spawn_ping(ping: Arc<Ping>) {
    thread::spawn(move || {
        let Ok(handle) = (unsafe { IcmpCreateFile() }) else { return };
        let payload = [0u8; 32];
        let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + payload.len() + 8];
        loop {
            if ping.wanted_at.lock().unwrap().elapsed() > PING_IDLE {
                thread::sleep(Duration::from_millis(500));
                continue;
            }
            let n = unsafe {
                IcmpSendEcho(handle, PING_TARGET, payload.as_ptr().cast(), payload.len() as u16, None, reply.as_mut_ptr().cast(), reply.len() as u32, 1000)
            };
            let ms = if n > 0 {
                read_icmp_reply(&reply).map_or(NO_PING, |r| if r.Status == 0 { r.RoundTripTime as u64 } else { NO_PING })
            } else {
                NO_PING
            };
            ping.ms.store(ms, Ordering::Relaxed);
            thread::sleep(PING_EVERY);
        }
        #[allow(unreachable_code)]
        unsafe {
            let _ = IcmpCloseHandle(handle);
        }
    });
}

fn read_icmp_reply(reply: &[u8]) -> Option<ICMP_ECHO_REPLY> {
    (reply.len() >= std::mem::size_of::<ICMP_ECHO_REPLY>())
        .then(|| unsafe { std::ptr::read_unaligned(reply.as_ptr() as *const ICMP_ECHO_REPLY) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pdh_luid_high_and_low() {
        assert_eq!(parse_luid("pid_1234_luid_0x00000000_0x000123AB_phys_0_eng_0_engtype_3D"), Some((0, 0x000123AB)));
        assert_eq!(parse_luid("luid_0x00000001_0xdeadbeef_phys_0"), Some((1, 0xDEADBEEF)));
        assert_eq!(parse_luid("luid_0xFFFFFFFF_0x1"), Some((u32::MAX, 1)));
        assert_eq!(parse_luid("pid_1234_phys_0_eng_0_engtype_3D"), None);
        assert_eq!(parse_luid("luid_0x_0x1234"), None);
        assert_eq!(parse_luid("luid_0x1234_0x"), None);
    }

    #[test]
    fn util_filters_by_luid_sums_per_engine_clamps_and_takes_max() {
        let nvidia = (0, 0x2000);
        let items = vec![
            // Intel (ignored when Nvidia matches)
            ("pid_100_luid_0x00000000_0x00001000_phys_0_eng_0_engtype_3D".to_string(), 16.0),
            ("pid_101_luid_0x00000000_0x00001000_phys_0_eng_1_engtype_VideoDecode".to_string(), 90.0),
            // Nvidia: two processes on 3D (sum = 19%), two on VideoDecode (sum = 42%), one on Copy (12%)
            ("pid_200_luid_0x00000000_0x00002000_phys_0_eng_0_engtype_3D".to_string(), 11.0),
            ("pid_201_luid_0x00000000_0x00002000_phys_0_eng_0_engtype_3D".to_string(), 8.0),
            ("pid_202_luid_0x00000000_0x00002000_phys_0_eng_2_engtype_VideoDecode".to_string(), 25.0),
            ("pid_203_luid_0x00000000_0x00002000_phys_0_eng_2_engtype_VideoDecode".to_string(), 17.0),
            ("pid_204_luid_0x00000000_0x00002000_phys_0_eng_1_engtype_Copy".to_string(), 12.0),
        ];
        assert_eq!(aggregate_util(&items, Some(nvidia)), 42.0);
    }

    #[test]
    fn util_clamps_each_engine_to_100_and_ignores_nan() {
        let gpu = (0, 0x2000);
        let items = vec![
            ("pid_1_luid_0x0_0x2000_phys_0_eng_0_engtype_3D".to_string(), 75.0),
            ("pid_2_luid_0x0_0x2000_phys_0_eng_0_engtype_3D".to_string(), 60.0),
            ("pid_3_luid_0x0_0x2000_phys_0_eng_1_engtype_Copy".to_string(), f64::NAN),
        ];
        assert_eq!(aggregate_util(&items, Some(gpu)), 100.0);
    }

    #[test]
    fn util_falls_back_to_3d_sum_when_no_luid_matches() {
        let missing = (0, 0x9999);
        let items = vec![
            ("pid_1_luid_0x0_0x1000_phys_0_eng_0_engtype_3D".to_string(), 16.0),
            ("pid_2_luid_0x0_0x2000_phys_0_eng_0_engtype_3D".to_string(), 19.0),
            ("pid_3_luid_0x0_0x2000_phys_0_eng_1_engtype_Copy".to_string(), 50.0),
            ("unparseable_engtype_3D".to_string(), f64::NAN),
        ];
        assert_eq!(aggregate_util(&items, Some(missing)), 35.0);
        assert_eq!(aggregate_util(&items, None), 35.0);
    }

    #[test]
    fn mem_filters_by_luid_and_falls_back_when_no_match() {
        let nvidia = (0, 0x2000);
        let items = vec![
            ("luid_0x00000000_0x00001000_phys_0".to_string(), 300_000_000.0),
            ("luid_0x00000000_0x00002000_phys_0".to_string(), 800_000_000.0),
        ];
        assert_eq!(aggregate_mem(&items, Some(nvidia)), 800_000_000);
        assert_eq!(aggregate_mem(&items, Some((0, 0x9999))), 1_100_000_000);
        assert_eq!(aggregate_mem(&items, None), 1_100_000_000);
    }

    #[test]
    fn read_icmp_reply_works_at_unaligned_offset() {
        let mut backing = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + 1];
        let mut sample = ICMP_ECHO_REPLY::default();
        sample.Status = 0;
        sample.RoundTripTime = 42;
        unsafe {
            std::ptr::write_unaligned(backing.as_mut_ptr().add(1) as *mut ICMP_ECHO_REPLY, sample);
        }
        let parsed = read_icmp_reply(&backing[1..]).unwrap();
        assert_eq!(parsed.Status, 0);
        assert_eq!(parsed.RoundTripTime, 42);
        assert!(read_icmp_reply(&backing[..4]).is_none());
    }
}
