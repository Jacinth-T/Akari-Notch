//! System stats for the Hardware tool: CPU, RAM, GPU (load + VRAM), ping, and top 5 apps by memory.
//! Stats are polled ~1×/s while shown (Hardware tab open, or gaming mode without ping).
//! Top apps are refreshed every 3 s only while the Hardware tab is open.
//!
//! - GPU load: performance counter "GPU Engine(*)", filtered to the selected
//!   adapter's LUID, summed per engine across processes, clamped to 100%, max
//!   across all engines (matching Task Manager).
//! - VRAM: "GPU Adapter Memory(*)\Dedicated Usage" filtered to that LUID + total
//!   dedicated VRAM from DXGI.
//! - Ping: ICMP echo to 1.1.1.1 on its own thread (every 2 s, only while polled with ping).
//! - Top apps: Toolhelp snapshot + OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION);
//!   skips unopenable processes. Uses PROCESS_MEMORY_COUNTERS_EX2::PrivateWorkingSetSize
//!   when supported, falling back to PROCESS_MEMORY_COUNTERS::WorkingSetSize.
//!   Groups msedgewebview2.exe under its verified non-shell ancestor app when parent
//!   creation time rules out PID reuse; otherwise groups by lowercase exe name.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::System;
use tauri::State;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::mixer;

/// 1.1.1.1 in network byte order.
const PING_TARGET: u32 = u32::from_le_bytes([1, 1, 1, 1]);
const PING_EVERY: Duration = Duration::from_secs(2);
/// The ping thread pauses after this long without a poll.
const PING_IDLE: Duration = Duration::from_secs(5);
/// "No ping" (timeout / offline).
const NO_PING: u64 = u64::MAX;

pub struct SystemState {
    probe: Mutex<Probe>,
    /// Cached (display_name, icon_png) per exe path for top apps.
    apps_cache: Mutex<HashMap<String, (String, Option<String>)>>,
}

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
        Self {
            probe: Mutex::new(Probe { sys: System::new(), gpu: Gpu::open(gpu_luid), gpu_name, gpu_total, ping }),
            apps_cache: Mutex::new(HashMap::new()),
        }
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
pub fn system_stats(full: bool, ping: Option<bool>, state: State<'_, SystemState>) -> Stats {
    let include_ping = ping.unwrap_or(full);
    let mut p = state.probe.lock().unwrap();
    p.sys.refresh_cpu_usage();
    p.sys.refresh_memory();
    if p.sys.cpus().is_empty() || p.sys.cpus()[0].brand().is_empty() {
        p.sys.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
    }
    // GPU counters and ICMP ping only run when requested by an active view.
    if include_ping {
        *p.ping.wanted_at.lock().unwrap() = Instant::now();
    }

    let (gpu, gpu_mem_used) = if full { p.gpu.as_ref().map(Gpu::read).unwrap_or((None, 0)) } else { (None, 0) };
    let ping_val = if include_ping { p.ping.ms.load(Ordering::Relaxed) } else { NO_PING };
    Stats {
        cpu: p.sys.global_cpu_usage(),
        cpu_name: p.sys.cpus().first().map(|c| clean_name(c.brand())).unwrap_or_default(),
        mem_used: p.sys.used_memory(),
        mem_total: p.sys.total_memory(),
        gpu,
        gpu_name: p.gpu_name.clone(),
        gpu_mem_used,
        gpu_mem_total: p.gpu_total,
        ping: (ping_val != NO_PING).then_some(ping_val),
    }
}

// ── Top 5 apps by memory ─────────────────────────────────────────────────────

const TOP_APPS_LIMIT: usize = 5;
const MAX_OWNER_DEPTH: usize = 16;

/// Generic shells and system hosts that launch unrelated apps (must not be treated
/// as the owner of an embedded WebView2 process).
const GENERIC_HOSTS: &[&str] = &[
    "explorer.exe",
    "svchost.exe",
    "services.exe",
    "wininit.exe",
    "winlogon.exe",
    "userinit.exe",
    "sihost.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wt.exe",
    "windowsterminal.exe",
    "conhost.exe",
    "taskmgr.exe",
    "runonce.exe",
    "dllhost.exe",
    "wmiprvse.exe",
    "system",
    "smss.exe",
    "csrss.exe",
    "lsass.exe",
    "fontdrvhost.exe",
    "applicationframehost.exe",
    "runtimebroker.exe",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MemMetric {
    PrivateWorkingSet,
    WorkingSet,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMemory {
    id: String,
    name: String,
    icon: Option<String>,
    bytes: u64,
    processes: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsSnapshot {
    apps: Vec<AppMemory>,
    /// "privateWorkingSet" | "workingSet" | "mixed"
    metric: &'static str,
}

#[derive(Clone, Debug)]
struct ProcSample {
    pid: u32,
    parent_pid: u32,
    exe_lower: String,
    exe_path: Option<String>,
    created_at: Option<u64>,
    mem_bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct AppGroup {
    id: String,
    exe_path: Option<String>,
    bytes: u64,
    processes: usize,
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[tauri::command]
pub async fn system_apps(state: State<'_, SystemState>) -> Result<AppsSnapshot, String> {
    let known: HashMap<String, (String, Option<String>)> = state.apps_cache.lock().unwrap().clone();
    let (snapshot, fresh) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let (samples, used_private, used_fallback) = collect_processes()?;
        let groups = aggregate_top_apps(&samples, TOP_APPS_LIMIT);
        let mut fresh = HashMap::new();
        let apps = groups
            .into_iter()
            .map(|g| {
                let (name, icon) = match g.exe_path.as_deref() {
                    Some(path) => known.get(path).cloned().unwrap_or_else(|| {
                        let info = (mixer::display_name(path), mixer::icon_png(path));
                        fresh.insert(path.to_string(), info.clone());
                        info
                    }),
                    None => (fallback_app_name(&g.id), None),
                };
                AppMemory { id: g.id, name, icon, bytes: g.bytes, processes: g.processes }
            })
            .collect();
        Ok((AppsSnapshot { apps, metric: metric_label(used_private, used_fallback) }, fresh))
    })
    .await
    .map_err(|e| e.to_string())??;

    if !fresh.is_empty() {
        state.apps_cache.lock().unwrap().extend(fresh);
    }
    Ok(snapshot)
}

fn collect_processes() -> Result<(Vec<ProcSample>, usize, usize), String> {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|e| format!("Failed to snapshot processes: {}", e.message()))?;
    let snap = OwnedHandle(snap);

    let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut samples = Vec::new();
    let mut used_private = 0usize;
    let mut used_fallback = 0usize;

    let first_ok = unsafe { Process32FirstW(snap.0, &mut entry) }.is_ok();
    if !first_ok {
        return Ok((samples, used_private, used_fallback));
    }

    loop {
        let pid = entry.th32ProcessID;
        if pid != 0 {
            if let Some((sample, metric)) = read_process_sample(pid, entry.th32ParentProcessID, &entry.szExeFile) {
                match metric {
                    MemMetric::PrivateWorkingSet => used_private += 1,
                    MemMetric::WorkingSet => used_fallback += 1,
                }
                samples.push(sample);
            }
        }
        if unsafe { Process32NextW(snap.0, &mut entry) }.is_err() {
            break;
        }
    }

    Ok((samples, used_private, used_fallback))
}

fn read_process_sample(pid: u32, parent_pid: u32, exe_file: &[u16]) -> Option<(ProcSample, MemMetric)> {
    // Skip processes that can't be opened (elevated, PPL, system, exited).
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let handle = OwnedHandle(handle);

    let (mem_bytes, metric) = read_process_memory(handle.0)?;
    let created_at = read_process_created_at(handle.0);
    let exe_path = read_process_path(handle.0);

    let len = exe_file.iter().position(|&c| c == 0).unwrap_or(exe_file.len());
    let exe_lower = String::from_utf16_lossy(&exe_file[..len]).to_lowercase();
    if exe_lower.is_empty() {
        return None;
    }

    Some((ProcSample { pid, parent_pid, exe_lower, exe_path, created_at, mem_bytes }, metric))
}

fn read_process_memory(handle: HANDLE) -> Option<(u64, MemMetric)> {
    unsafe {
        let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        if GetProcessMemoryInfo(handle, (&mut ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(), ex2.cb).is_ok() {
            return Some((ex2.PrivateWorkingSetSize as u64, MemMetric::PrivateWorkingSet));
        }
        let mut basic = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        GetProcessMemoryInfo(handle, &mut basic, basic.cb)
            .ok()
            .map(|()| (basic.WorkingSetSize as u64, MemMetric::WorkingSet))
    }
}

fn read_process_created_at(handle: HANDLE) -> Option<u64> {
    unsafe {
        let (mut creation, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()?;
        Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
    }
}

fn read_process_path(handle: HANDLE) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()
            .map(|()| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn metric_label(used_private: usize, used_fallback: usize) -> &'static str {
    match (used_private, used_fallback) {
        (_, 0) => "privateWorkingSet",
        (0, _) => "workingSet",
        _ => "mixed",
    }
}

fn is_generic_host(exe_lower: &str) -> bool {
    GENERIC_HOSTS.contains(&exe_lower)
}

fn fallback_app_name(exe_lower: &str) -> String {
    let stem = exe_lower.strip_suffix(".exe").unwrap_or(exe_lower);
    let mut chars = stem.chars();
    chars.next().map(|f| f.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Resolves the grouping owner for a process:
/// - `msedgewebview2.exe` is embedded inside a host app, so climb its parent chain while
///   both creation times are known and `child.created_at >= parent.created_at` (ruling out
///   PID reuse) until reaching a non-shell owner app.
/// - `chrome.exe` and all other apps group by lowercase exe name; Chrome is intentionally
///   not rolled up to its parent because clicking a link in another app can spawn Chrome
///   under that app without it owning Chrome.
fn resolve_owner<'a>(start: &'a ProcSample, by_pid: &'a HashMap<u32, &'a ProcSample>) -> &'a ProcSample {
    if start.exe_lower != "msedgewebview2.exe" {
        return start;
    }

    let mut cur = start;
    let mut seen = [0u32; MAX_OWNER_DEPTH];
    for i in 0..MAX_OWNER_DEPTH {
        seen[i] = cur.pid;
        let Some(parent) = by_pid.get(&cur.parent_pid).copied() else {
            return start;
        };
        if seen[..=i].contains(&parent.pid) {
            return start;
        }
        let (Some(child_t), Some(parent_t)) = (cur.created_at, parent.created_at) else {
            return start;
        };
        if child_t < parent_t {
            return start;
        }
        if parent.exe_lower == "msedgewebview2.exe" {
            cur = parent;
            continue;
        }
        if is_generic_host(&parent.exe_lower) {
            return start;
        }
        return parent;
    }
    start
}

fn aggregate_top_apps(samples: &[ProcSample], limit: usize) -> Vec<AppGroup> {
    let by_pid: HashMap<u32, &ProcSample> = samples.iter().map(|s| (s.pid, s)).collect();
    let mut groups: HashMap<&str, AppGroup> = HashMap::new();

    for sample in samples {
        if sample.mem_bytes == 0 {
            continue;
        }
        let owner = resolve_owner(sample, &by_pid);
        let entry = groups.entry(owner.exe_lower.as_str()).or_insert_with(|| AppGroup {
            id: owner.exe_lower.clone(),
            exe_path: owner.exe_path.clone(),
            bytes: 0,
            processes: 0,
        });
        if entry.exe_path.is_none() && owner.exe_path.is_some() {
            entry.exe_path = owner.exe_path.clone();
        }
        entry.bytes = entry.bytes.saturating_add(sample.mem_bytes);
        entry.processes += 1;
    }

    let mut list: Vec<AppGroup> = groups.into_values().collect();
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id)));
    list.truncate(limit);
    list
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

    fn proc_sample(pid: u32, parent_pid: u32, exe: &str, created_at: Option<u64>, mem_bytes: u64) -> ProcSample {
        ProcSample {
            pid,
            parent_pid,
            exe_lower: exe.to_string(),
            exe_path: Some(format!(r"C:\Apps\{exe}")),
            created_at,
            mem_bytes,
        }
    }

    #[test]
    fn webview2_groups_under_verified_owner_multi_hop() {
        let samples = vec![
            proc_sample(10, 1, "ms-teams.exe", Some(100), 200),
            proc_sample(20, 10, "msedgewebview2.exe", Some(110), 300),
            proc_sample(21, 20, "msedgewebview2.exe", Some(120), 500),
        ];
        let top = aggregate_top_apps(&samples, 5);
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].id, "ms-teams.exe");
        assert_eq!(top[0].bytes, 1000);
        assert_eq!(top[0].processes, 3);
    }

    #[test]
    fn webview2_falls_back_on_shell_missing_parent_pid_reuse_or_cycle() {
        let shell = vec![
            proc_sample(10, 1, "explorer.exe", Some(10), 100),
            proc_sample(20, 10, "msedgewebview2.exe", Some(20), 400),
        ];
        assert_eq!(aggregate_top_apps(&shell, 5)[0].id, "msedgewebview2.exe");

        let reused = vec![
            proc_sample(10, 1, "discord.exe", Some(500), 100),
            proc_sample(20, 10, "msedgewebview2.exe", Some(200), 400),
        ];
        assert_eq!(aggregate_top_apps(&reused, 5)[0].id, "msedgewebview2.exe");

        let missing = vec![proc_sample(20, 999, "msedgewebview2.exe", Some(200), 400)];
        assert_eq!(aggregate_top_apps(&missing, 5)[0].id, "msedgewebview2.exe");

        let no_time = vec![
            proc_sample(10, 1, "widgets.exe", None, 100),
            proc_sample(20, 10, "msedgewebview2.exe", Some(200), 400),
        ];
        assert_eq!(aggregate_top_apps(&no_time, 5)[0].id, "msedgewebview2.exe");

        let cycle = vec![
            proc_sample(10, 20, "msedgewebview2.exe", Some(100), 100),
            proc_sample(20, 10, "msedgewebview2.exe", Some(100), 200),
        ];
        let top = aggregate_top_apps(&cycle, 5);
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].id, "msedgewebview2.exe");
        assert_eq!(top[0].bytes, 300);
    }

    #[test]
    fn chrome_stays_grouped_by_exe_not_parent_app() {
        let samples = vec![
            proc_sample(10, 1, "discord.exe", Some(100), 200),
            proc_sample(20, 10, "chrome.exe", Some(200), 300),
            proc_sample(21, 20, "chrome.exe", Some(210), 400),
        ];
        let top = aggregate_top_apps(&samples, 5);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].id, "chrome.exe");
        assert_eq!(top[0].bytes, 700);
        assert_eq!(top[0].processes, 2);
        assert_eq!(top[1].id, "discord.exe");
    }

    #[test]
    fn aggregate_top_apps_sorts_truncates_and_skips_zero() {
        let samples = vec![
            proc_sample(1, 0, "a.exe", Some(1), 10),
            proc_sample(2, 0, "b.exe", Some(1), 20),
            proc_sample(3, 0, "c.exe", Some(1), 30),
            proc_sample(4, 0, "d.exe", Some(1), 40),
            proc_sample(5, 0, "e.exe", Some(1), 50),
            proc_sample(6, 0, "f.exe", Some(1), 60),
            proc_sample(7, 0, "zero.exe", Some(1), 0),
            proc_sample(8, 0, "tie1.exe", Some(1), 50),
        ];
        let top = aggregate_top_apps(&samples, 5);
        let ids: Vec<&str> = top.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["f.exe", "e.exe", "tie1.exe", "d.exe", "c.exe"]);
    }

    #[test]
    fn metric_label_reports_actual_source() {
        assert_eq!(metric_label(10, 0), "privateWorkingSet");
        assert_eq!(metric_label(0, 0), "privateWorkingSet");
        assert_eq!(metric_label(0, 5), "workingSet");
        assert_eq!(metric_label(4, 2), "mixed");
    }
}
