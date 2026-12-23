#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_ctx;
mod app_types;
mod audio_alarm;
mod backend;
mod gfx;
mod perf;
mod platform;
mod state;
mod ui;
mod views;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_CONTROL, VK_MENU, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW, SetCursor, SetTimer, SetWindowPos,
    ShowWindow, TranslateMessage, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SW_SHOWNA, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::app::App;
use crate::app_ctx::{AppContext, AppEvent, WM_APP_EVENT, WM_APP_OPEN, WM_APP_TRAY};
use crate::app_types::NotchStatus;
use crate::backend::{apps, audio, clipboard, display, hit_test, media};
use crate::gfx::device::{GfxDevice, LOGICAL_H, LOGICAL_W};
use crate::platform::{autostart, drop_target, single_instance, tray};
use crate::state::DesignMode;
use crate::ui::CursorKind;

const HOTKEY_ID: i32 = 1;
const TIMER_PERIODIC: usize = 2;
const WM_APP_VSYNC: u32 = 0x8000 + 104;
const POWER_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);
const REFRESH_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerMode {
    Ac,
    Battery,
}

impl PowerMode {
    fn as_str(self) -> &'static str {
        match self {
            PowerMode::Ac => "ac",
            PowerMode::Battery => "battery",
        }
    }
}

/// Maps `SYSTEM_POWER_STATUS` fields to steady pacing mode:
/// AC (`1`), no system battery (`128`), or unknown (`255`) all render at native refresh.
fn power_mode_from_status(ac_line: u8, battery_flag: u8) -> PowerMode {
    if ac_line == 1
        || ac_line == 255
        || battery_flag == 128
        || (battery_flag != 255 && (battery_flag & 128) != 0)
    {
        PowerMode::Ac
    } else {
        PowerMode::Battery
    }
}

/// Even-cadence vsync divisor: always 1 on AC; `max(1, floor(refresh_hz / 60))` on battery.
fn frame_divisor(mode: PowerMode, refresh_hz: f64) -> u32 {
    match mode {
        PowerMode::Ac => 1,
        PowerMode::Battery => {
            if !refresh_hz.is_finite() || refresh_hz <= 0.0 {
                1
            } else {
                (refresh_hz / 60.0).floor().max(1.0) as u32
            }
        }
    }
}

fn query_power_mode() -> PowerMode {
    let mut status = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    let ok = unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut status).is_ok() };
    if ok {
        power_mode_from_status(status.ACLineStatus, status.BatteryFlag)
    } else {
        PowerMode::Ac
    }
}

fn query_dwm_refresh_hz() -> f64 {
    let mut info = windows::Win32::Graphics::Dwm::DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<windows::Win32::Graphics::Dwm::DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        windows::Win32::Graphics::Dwm::DwmGetCompositionTimingInfo(HWND::default(), &mut info).is_ok()
    };
    if ok && info.qpcRefreshPeriod > 0 {
        let hz = qpc_freq() / info.qpcRefreshPeriod as f64;
        if hz.is_finite() && hz > 1.0 && hz <= 1000.0 {
            return hz;
        }
    }
    0.0
}

fn format_pacing_label(mode: PowerMode, refresh_hz: f64, divisor: u32) -> String {
    let eff_fps = if refresh_hz.is_finite() && refresh_hz > 0.0 {
        refresh_hz / divisor.max(1) as f64
    } else {
        0.0
    };
    format!(
        "mode={} divisor={divisor} refresh_hz={refresh_hz:.2} eff_fps={eff_fps:.2}",
        mode.as_str()
    )
}

fn current_monitor_id(hwnd: HWND) -> isize {
    unsafe {
        windows::Win32::Graphics::Gdi::MonitorFromWindow(
            hwnd,
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
        )
        .0 as isize
    }
}

/// Presents strictly every `divisor`-th vsync with no alternating cadence.
struct DivisorPacer {
    divisor: u32,
    count: u32,
}

impl DivisorPacer {
    fn new(divisor: u32) -> Self {
        Self {
            divisor: divisor.max(1),
            count: 0,
        }
    }

    fn set_divisor(&mut self, divisor: u32) {
        let d = divisor.max(1);
        if self.divisor != d {
            self.divisor = d;
            self.count = 0;
        }
    }

    fn reset(&mut self) {
        self.count = 0;
    }

    fn on_vsync(&mut self) -> bool {
        if self.count == 0 {
            self.count = if self.divisor == 1 { 0 } else { 1 };
            true
        } else {
            self.count = self.count.saturating_add(1);
            if self.count >= self.divisor {
                self.count = 0;
            }
            false
        }
    }
}

struct VsyncPacer {
    state: std::sync::Arc<(std::sync::Mutex<(bool, bool)>, std::sync::Condvar)>,
    pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    divisor: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl VsyncPacer {
    fn spawn(hwnd: HWND, initial_divisor: u32) -> Self {
        let state = std::sync::Arc::new((std::sync::Mutex::new((false, false)), std::sync::Condvar::new()));
        let pending = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let divisor = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(initial_divisor.max(1)));
        let st2 = std::sync::Arc::clone(&state);
        let p2 = std::sync::Arc::clone(&pending);
        let d2 = std::sync::Arc::clone(&divisor);
        let hwnd_raw = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("notch-vsync".into())
            .spawn(move || {
                let mut pacer = DivisorPacer::new(initial_divisor);
                loop {
                    let woke_from_idle = {
                        let (lock, cvar) = &*st2;
                        let Ok(mut guard) = lock.lock() else { return };
                        let mut slept = false;
                        while !guard.0 && !guard.1 {
                            slept = true;
                            match cvar.wait(guard) {
                                Ok(g) => guard = g,
                                Err(_) => return,
                            }
                        }
                        if guard.1 {
                            return;
                        }
                        slept
                    };
                    if woke_from_idle {
                        pacer.reset();
                    }
                    let ok = unsafe { windows::Win32::Graphics::Dwm::DwmFlush().is_ok() };
                    if !ok {
                        std::thread::sleep(std::time::Duration::from_millis(16));
                    }
                    let active = st2.0.lock().map(|g| g.0 && !g.1).unwrap_or(false);
                    if !active {
                        pacer.reset();
                        continue;
                    }
                    pacer.set_divisor(d2.load(std::sync::atomic::Ordering::Acquire));
                    if !pacer.on_vsync() {
                        continue;
                    }
                    if !p2.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_VSYNC,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });
        Self { state, pending, divisor }
    }

    fn set_divisor(&self, divisor: u32) {
        self.divisor.store(divisor.max(1), std::sync::atomic::Ordering::Release);
    }

    fn set_active(&self, active: bool) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            if guard.0 != active {
                guard.0 = active;
                if active {
                    cvar.notify_one();
                }
            }
        }
    }

    fn stop(&self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.0 = false;
            guard.1 = true;
            cvar.notify_all();
        }
    }
}

fn qpc_now() -> i64 {
    let mut c = 0i64;
    unsafe {
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut c);
    }
    c
}

fn qpc_freq() -> f64 {
    static FREQ: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *FREQ.get_or_init(|| {
        let mut f = 0i64;
        unsafe {
            let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
        }
        if f > 0 { f as f64 } else { 1_000_000.0 }
    })
}

struct WindowState {
    app: App,
    gfx: GfxDevice,
    tray: tray::Tray,
    rx: mpsc::Receiver<AppEvent>,
    vsync: VsyncPacer,
    anim_running: bool,
    last_frame_qpc: i64,
    power_mode: PowerMode,
    refresh_hz: f64,
    divisor: u32,
    last_monitor: isize,
    last_power_check: std::time::Instant,
    last_refresh_check: std::time::Instant,
}

impl WindowState {
    fn sync_pacing(&mut self, hwnd: HWND, force_power: bool, force_refresh: bool) {
        let now = std::time::Instant::now();
        let next_mode = if force_power {
            self.last_power_check = now;
            query_power_mode()
        } else {
            self.power_mode
        };
        let next_hz = if force_refresh {
            self.last_refresh_check = now;
            self.last_monitor = current_monitor_id(hwnd);
            query_dwm_refresh_hz()
        } else {
            self.refresh_hz
        };
        let next_div = frame_divisor(next_mode, next_hz);
        let changed = next_mode != self.power_mode
            || next_div != self.divisor
            || (next_hz - self.refresh_hz).abs() >= 0.5;
        self.power_mode = next_mode;
        self.refresh_hz = next_hz;
        self.divisor = next_div;
        self.vsync.set_divisor(next_div);
        if changed && perf::enabled() {
            perf::log(&format!(
                "PACING {}",
                format_pacing_label(next_mode, next_hz, next_div)
            ));
        }
    }
}

thread_local! {
    static WIN_STATE: RefCell<Option<WindowState>> = const { RefCell::new(None) };
    static PENDING_DPI_SCALE: Cell<Option<f32>> = const { Cell::new(None) };
    static PENDING_UTF16: RefCell<Utf16Decoder> = const { RefCell::new(Utf16Decoder { high: None }) };
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let dir = std::env::var_os("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("Akari Notch"))
            .unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("crash.log");
        let existing = std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
        let line = format!("[{}] PANIC: {}\n", state::now_ms(), info);
        if existing > 256 * 1024 {
            let _ = std::fs::write(&log_path, line);
        } else {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }));
}

fn dump_screenshots(dir: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (tx, _rx) = mpsc::channel();
    let ctx = AppContext::new(tx);
    let mut app = App::new(ctx);
    app.populate_showcase();

    let mut gfx = GfxDevice::new_headless(1.0).map_err(|e| e.to_string())?;
    let backdrop = Some([28u8, 36u8, 62u8]); // deep slate blue backdrop matching docs screenshots

    let shots: &[(&str, NotchStatus, &str, DesignMode)] = &[
        ("closed", NotchStatus::Closed, "overview", DesignMode::Classic),
        ("overview", NotchStatus::Open, "overview", DesignMode::Classic),
        ("media", NotchStatus::Open, "media", DesignMode::Classic),
        ("timer", NotchStatus::Open, "timer", DesignMode::Classic),
        ("todos", NotchStatus::Open, "todos", DesignMode::Classic),
        ("notes", NotchStatus::Open, "notes", DesignMode::Classic),
        ("clipboard", NotchStatus::Open, "clipboard", DesignMode::Classic),
        ("shelf", NotchStatus::Open, "shelf", DesignMode::Classic),
        ("ask", NotchStatus::Open, "ask", DesignMode::Classic),
        ("convert", NotchStatus::Open, "convert", DesignMode::Classic),
        ("trading", NotchStatus::Open, "trading", DesignMode::Classic),
        ("usage", NotchStatus::Open, "usage", DesignMode::Classic),
        ("weather", NotchStatus::Open, "weather", DesignMode::Classic),
        ("system", NotchStatus::Open, "system", DesignMode::Classic),
        ("discord", NotchStatus::Open, "discord", DesignMode::Classic),
        ("vault", NotchStatus::Open, "vault", DesignMode::Classic),
        ("apps", NotchStatus::Open, "apps", DesignMode::Classic),
        ("launchpad", NotchStatus::Open, "launchpad", DesignMode::Classic),
        ("settings", NotchStatus::Open, "settings", DesignMode::Classic),
        ("techno", NotchStatus::Open, "overview", DesignMode::Techno),
    ];

    let mut app_idle = App::new(AppContext::new(mpsc::channel().0));
    app_idle.showcase_mode = true;
    app_idle.persisted.settings.units.clock = crate::state::ClockFormat::H24;
    app_idle.status = NotchStatus::Closed;
    app_idle.update_shape_targets(true);
    {
        let out = dir.join("closed_idle.png");
        let mut ui = std::mem::take(&mut app_idle.ui);
        let res = gfx.render_to_png(LOGICAL_W, LOGICAL_H, backdrop, &out, |canvas| {
            views::draw_notch(canvas, &mut ui, &mut app_idle);
        });
        app_idle.ui = ui;
        res?;
    }

    for &(name, status, tab, design) in shots {
        app.status = status;
        app.active_tab = tab.into();
        app.persisted.settings.design = design;
        app.update_shape_targets(true);
        app.ui.pills.clear();
        app.ui.switches.clear();
        app.ui.anim_time = 1.25;
        let out = dir.join(format!("{name}.png"));
        let mut ui = std::mem::take(&mut app.ui);
        let res = gfx.render_to_png(LOGICAL_W, LOGICAL_H, backdrop, &out, |canvas| {
            views::draw_notch(canvas, &mut ui, &mut app);
        });
        app.ui = ui;
        res?;
        println!("Saved {}", out.display());
    }
    Ok(())
}

fn main() {
    install_panic_hook();

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--fps-unlock") {
        let sid = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("");
        std::process::exit(backend::fps::elevated_unlock(sid));
    }
    if let Some(pos) = args.iter().position(|a| a == "--dump-screenshots") {
        let out_dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("screenshots"));
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = OleInitialize(None);
        }
        let code = match dump_screenshots(out_dir) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("dump-screenshots failed: {e}");
                1
            }
        };
        unsafe { OleUninitialize(); }
        std::process::exit(code);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }

    let Some(_instance_guard) = single_instance::SingleInstanceGuard::acquire() else {
        unsafe { OleUninitialize(); }
        return;
    };

    let (tx, rx) = mpsc::channel::<AppEvent>();
    let ctx = AppContext::new(tx);

    // Load persisted display settings before creating the window so it starts on the
    // configured monitor at that monitor's DPI.
    let mut app = App::new(ctx.clone());
    display::set_config(
        display::Config {
            hide_fullscreen: app.persisted.settings.display.visibility
                == crate::state::VisibilityMode::HideFullscreen,
            monitor: app.persisted.settings.display.monitor.clone(),
            offset: app.persisted.settings.display.offset,
            gaming: app.persisted.settings.gaming.mode != crate::state::GamingMode::Off,
        },
        &ctx.display,
    );
    let (init_x, init_y, init_w, init_h, _init_scale) =
        display::target_placement(&ctx.display, LOGICAL_W as f64, LOGICAL_H as f64)
            .unwrap_or((0, 0, LOGICAL_W as i32, LOGICAL_H as i32, 1.0));

    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("AkariNotchWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let ex_style = WS_EX_TOOLWINDOW
            | WS_EX_TOPMOST
            | WS_EX_NOACTIVATE
            | WS_EX_LAYERED
            | WS_EX_NOREDIRECTIONBITMAP;
        CreateWindowExW(
            ex_style,
            class_name,
            w!("Akari Notch"),
            WS_POPUP,
            init_x,
            init_y,
            init_w,
            init_h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .expect("create notch window")
    };

    ctx.set_hwnd(hwnd);
    display::place_hwnd(hwnd, &ctx.display);
    let scale = display::monitor_scale_for_hwnd(hwnd);
    let init_power = query_power_mode();
    let init_hz = query_dwm_refresh_hz();
    let init_divisor = frame_divisor(init_power, init_hz);
    let init_pacing_label = format_pacing_label(init_power, init_hz, init_divisor);
    let mut gfx =
        GfxDevice::new_for_window(hwnd, scale, &init_pacing_label).expect("init Direct2D/DirectComposition");
    let tray = tray::Tray::install(hwnd);
    drop_target::register(hwnd, ctx.clone());

    unsafe {
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        let _ = SetTimer(Some(hwnd), TIMER_PERIODIC, 100, None);
    }

    app.startup_sync();
    let _ = PENDING_DPI_SCALE.with(|p| p.take());
    let _ = gfx.set_scale(display::monitor_scale_for_hwnd(hwnd));
    autostart::enable_once(&ctx.app_data_dir);

    let mut tray_mut = tray;
    tray_mut.set_focus_checked(app.persisted.focus_mode);

    WIN_STATE.with(|cell| {
        let now = std::time::Instant::now();
        *cell.borrow_mut() = Some(WindowState {
            app,
            gfx,
            tray: tray_mut,
            rx,
            vsync: VsyncPacer::spawn(hwnd, init_divisor),
            anim_running: false,
            last_frame_qpc: qpc_now(),
            power_mode: init_power,
            refresh_hz: init_hz,
            divisor: init_divisor,
            last_monitor: current_monitor_id(hwnd),
            last_power_check: now,
            last_refresh_check: now,
        });
    });

    // Spawn background monitor threads
    perf::start_watchdog();
    hit_test::spawn(ctx.clone());
    display::spawn(ctx.clone());
    media::spawn(ctx.clone());
    clipboard::spawn(ctx.clone());
    audio::spawn(ctx.clone());
    apps::spawn(ctx.clone());

    // Initial frame
    render_and_schedule(hwnd, 0.016);

    // Win32 message loop
    unsafe {
        let mut msg = MSG::default();
        loop {
            perf::set_idle();
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            perf::heartbeat();
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    WIN_STATE.with(|cell| {
        if let Some(mut st) = cell.borrow_mut().take() {
            st.app.flush_pending_saves();
        }
    });
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        OleUninitialize();
    }
}

fn render_and_schedule(hwnd: HWND, dt: f32) {
    let _sec_render = perf::enter_section(perf::SEC_RENDER);
    let mut should_quit = false;
    let mut recreate_scale: Option<f32> = None;
    WIN_STATE.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else { return };
        let Some(st) = borrow.as_mut() else { return };

        let cur_mon = current_monitor_id(hwnd);
        if cur_mon != st.last_monitor {
            st.sync_pacing(hwnd, false, true);
        }
        let dpi_dirty = PENDING_DPI_SCALE.with(|p| p.take()).is_some();
        let target_scale = display::monitor_scale_for_hwnd(hwnd);
        if dpi_dirty || (st.gfx.scale - target_scale).abs() >= 0.001 {
            if let Err(err) = st.gfx.set_scale(target_scale) {
                if GfxDevice::is_device_lost_error(&err) {
                    recreate_scale = Some(target_scale);
                    return;
                }
            }
            if !display::is_placing() {
                let (want_w, want_h) =
                    display::scaled_size(LOGICAL_W as f64, LOGICAL_H as f64, target_scale as f64);
                let mut wr = RECT::default();
                let need_resize = unsafe {
                    GetWindowRect(hwnd, &mut wr).is_ok()
                        && ((wr.right - wr.left) != want_w || (wr.bottom - wr.top) != want_h)
                };
                if need_resize {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            want_w,
                            want_h,
                            SWP_NOMOVE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            st.app.ctx.hit_test.refresh();
            st.app.needs_render = true;
        }

        let anim = {
            let _sec = perf::enter_section(perf::SEC_TICK);
            st.app.tick(dt)
        };
        st.tray.set_focus_checked(st.app.persisted.focus_mode);
        if st.app.quit_requested {
            should_quit = true;
            return;
        }
        let should_draw_now = if st.anim_running && dt <= 0.0 {
            if st.refresh_hz.is_finite() && st.refresh_hz > 0.0 {
                let now_qpc = qpc_now();
                let since_last = now_qpc.saturating_sub(st.last_frame_qpc) as f64 / qpc_freq();
                since_last >= (st.divisor.max(1) as f64 / st.refresh_hz) * 0.85
            } else {
                st.app.needs_render || anim
            }
        } else {
            st.app.needs_render || anim
        };
        if should_draw_now && (st.app.needs_render || anim) {
            st.app.needs_render = false;
            let mut ui = std::mem::take(&mut st.app.ui);
            let render_res = st.gfx.render(dt, |canvas| {
                let _sec = perf::enter_section(perf::SEC_DRAW_NOTCH);
                views::draw_notch(canvas, &mut ui, &mut st.app);
            });
            st.app.ui = ui;
            if dt <= 0.0 && anim {
                st.last_frame_qpc = qpc_now();
            }
            if let Err(err) = render_res {
                if GfxDevice::is_device_lost_error(&err) {
                    recreate_scale = Some(target_scale);
                    st.app.needs_render = true;
                }
            }
            // Push the newly rendered animated hit rect immediately so hit_test tracks it.
            let _sec = perf::enter_section(perf::SEC_SYNC_HIT_TEST);
            st.app.sync_hit_test();
        }
        if anim && !st.anim_running {
            st.anim_running = true;
            st.last_frame_qpc = qpc_now();
            st.vsync.set_active(true);
        } else if !anim && st.anim_running {
            st.anim_running = false;
            st.vsync.set_active(false);
        }
    });
    if should_quit {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    if let Some(scale) = recreate_scale {
        let pacing_label = WIN_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|b| b.as_ref().map(|st| format_pacing_label(st.power_mode, st.refresh_hz, st.divisor)))
                .unwrap_or_default()
        });
        if let Ok(new_gfx) = GfxDevice::new_for_window(hwnd, scale, &pacing_label) {
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.gfx = new_gfx;
                        st.app.needs_render = true;
                        st.app.ctx.hit_test.refresh();
                    }
                }
            });
        }
    }
}

fn drain_events(hwnd: HWND) {
    let _sec = perf::enter_section(perf::SEC_DRAIN_EVENTS);
    let mut evs = Vec::new();
    WIN_STATE.with(|cell| {
        if let Ok(borrow) = cell.try_borrow() {
            if let Some(st) = borrow.as_ref() {
                while let Ok(ev) = st.rx.try_recv() {
                    evs.push(ev);
                }
            }
        }
    });
    if evs.is_empty() {
        return;
    }
    WIN_STATE.with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            if let Some(st) = borrow.as_mut() {
                for ev in evs {
                    let _sec = perf::enter_section(perf::SEC_ON_EVENT);
                    st.app.on_event(ev);
                }
            }
        }
    });
    render_and_schedule(hwnd, 0.0);
}

fn dip_xy(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
    (x, y)
}

fn key_down(vk: i32) -> bool {
    unsafe { GetKeyState(vk) as u16 & 0x8000 != 0 }
}

fn current_scale(hwnd: HWND) -> f32 {
    WIN_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.gfx.scale))
            .unwrap_or_else(|| display::monitor_scale_for_hwnd(hwnd))
    })
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_EVENT => {
            let _sec = perf::enter_section(perf::SEC_WND_PROC);
            drain_events(hwnd);
            LRESULT(0)
        }
        WM_APP_OPEN => {
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.on_event(AppEvent::Open(None));
                    }
                }
            });
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let tray_info = WIN_STATE.with(|cell| {
                cell.try_borrow().ok().and_then(|b| {
                    b.as_ref().map(|st| (st.tray.focus_checked(), st.app.ctx.clone()))
                })
            });
            if let Some((focus_checked, ctx)) = tray_info {
                // Run blocking TrackPopupMenu outside WIN_STATE borrow so timers/events/alarms stay alive.
                let next_focus = tray::handle_tray_message(hwnd, focus_checked, lparam, &ctx);
                if let Some(next) = next_focus {
                    WIN_STATE.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                st.tray.set_focus_checked(next);
                            }
                        }
                    });
                }
            }
            drain_events(hwnd);
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.app.on_event(AppEvent::Shortcut);
                        }
                    }
                });
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let _sec = perf::enter_section(perf::SEC_INPUT_MOUSE);
            let (x, y) = dip_xy(lparam, current_scale(hwnd));
            let mk_lbutton = (wparam.0 & 0x0001) != 0;
            let mut released_stuck = false;
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if should_release_stuck_drag(st.app.has_pointer_capture(), mk_lbutton) {
                            released_stuck = true;
                            st.app.handle_pointer_up(x, y);
                        } else {
                            st.app.handle_pointer_move(x, y);
                        }
                    }
                }
            });
            if released_stuck {
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                if perf::enabled() {
                    perf::log(&format!("WM_MOUSEMOVE stuck-drag guard released at ({x:.1},{y:.1})"));
                }
            }
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _sec = perf::enter_section(perf::SEC_INPUT_MOUSE);
            let (x, y) = dip_xy(lparam, current_scale(hwnd));
            let mut want_capture = false;
            let mut active_slider = false;
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.handle_pointer_down(x, y);
                        want_capture = st.app.has_pointer_capture();
                        active_slider = st.app.active_slider.is_some();
                    }
                }
            });
            let mut prev_cap = 0isize;
            let mut after_cap = 0isize;
            if want_capture {
                prev_cap = SetCapture(hwnd).0 as isize;
                after_cap = GetCapture().0 as isize;
            }
            if perf::enabled() {
                let ex = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                );
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                perf::log(&format!(
                    "WM_LBUTTONDOWN ({x:.1},{y:.1}) hwnd={} tid={tid} want_cap={want_capture} slider={active_slider} prev_cap={prev_cap} after_cap={after_cap} transp={}",
                    hwnd.0 as isize,
                    (ex & 0x20) != 0
                ));
            }
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = dip_xy(lparam, current_scale(hwnd));
            let cap_before = GetCapture().0 as isize;
            let mut slider_before = false;
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        slider_before = st.app.active_slider.is_some();
                        st.app.handle_pointer_up(x, y);
                    }
                }
            });
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            if perf::enabled() {
                let ex = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                );
                perf::log(&format!(
                    "WM_LBUTTONUP ({x:.1},{y:.1}) cap_before={cap_before} slider_before={slider_before} transp={}",
                    (ex & 0x20) != 0
                ));
            }
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if perf::enabled() {
                perf::log(&format!(
                    "WM_CAPTURECHANGED new_hwnd={} self_hwnd={}",
                    lparam.0, hwnd.0 as isize
                ));
            }
            if lparam.0 != hwnd.0 as isize {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.app.cancel_active_drags();
                        }
                    }
                });
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = dip_xy(lparam, current_scale(hwnd));
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.handle_right_click(x, y);
                    }
                }
            });
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut pt = windows::Win32::Foundation::POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let s = current_scale(hwnd);
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.handle_wheel(pt.x as f32 / s, pt.y as f32 / s, delta, 0.0);
                    }
                }
            });
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut pt = windows::Win32::Foundation::POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let s = current_scale(hwnd);
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.handle_wheel(pt.x as f32 / s, pt.y as f32 / s, 0.0, delta);
                    }
                }
            });
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let _sec = perf::enter_section(perf::SEC_INPUT_KEY);
            let ctrl = key_down(VK_CONTROL.0 as i32);
            let shift = key_down(VK_SHIFT.0 as i32);
            let alt = key_down(VK_MENU.0 as i32);
            let vk = wparam.0 as u32;
            if msg == WM_SYSKEYDOWN && !should_handle_sys_key(vk, alt) {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.app.handle_key(vk, ctrl, shift, alt);
                    }
                }
            });
            render_and_schedule(hwnd, 0.0);
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = PENDING_UTF16.with(|d| d.borrow_mut().push((wparam.0 & 0xFFFF) as u16));
            if let Some(ch) = ch {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.app.handle_char(ch);
                        }
                    }
                });
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.app.on_deactivate();
                        }
                    }
                });
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let scale = display::dpi_to_scale((wparam.0 & 0xFFFF) as u32);
            let mut applied = false;
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        applied = true;
                        let _ = st.gfx.set_scale(scale);
                        if !display::is_placing() {
                            let suggested = (lparam.0 != 0).then(|| *(lparam.0 as *const RECT));
                            display::place_on_suggested_monitor(
                                hwnd,
                                suggested,
                                scale,
                                &st.app.ctx.display,
                            );
                        }
                        st.sync_pacing(hwnd, false, true);
                        st.app.ctx.hit_test.refresh();
                        st.app.needs_render = true;
                    } else {
                        PENDING_DPI_SCALE.with(|p| p.set(Some(scale)));
                    }
                } else {
                    PENDING_DPI_SCALE.with(|p| p.set(Some(scale)));
                }
            });
            if applied {
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            let mut applied = false;
            WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        applied = true;
                        display::place_hwnd(hwnd, &st.app.ctx.display);
                        let scale = display::monitor_scale_for_hwnd(hwnd);
                        let _ = st.gfx.set_scale(scale);
                        st.sync_pacing(hwnd, false, true);
                        st.app.ctx.hit_test.refresh();
                        st.app.needs_render = true;
                    }
                }
            });
            if applied {
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_POWERBROADCAST => {
            if wparam.0 as u32 == windows::Win32::UI::WindowsAndMessaging::PBT_APMPOWERSTATUSCHANGE {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.sync_pacing(hwnd, true, false);
                        }
                    }
                });
            }
            LRESULT(1)
        }
        WM_SETCURSOR => {
            let kind = WIN_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.app.last_cursor))
                    .unwrap_or(CursorKind::Default)
            });
            let cur_id = match kind {
                CursorKind::Default => IDC_ARROW,
                CursorKind::Pointer => IDC_HAND,
                CursorKind::IBeam => IDC_IBEAM,
                CursorKind::Grab | CursorKind::Grabbing => IDC_SIZEALL,
            };
            if let Ok(c) = LoadCursorW(None, cur_id) {
                SetCursor(Some(c));
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_VSYNC => {
            let _sec = perf::enter_section(perf::SEC_VSYNC_FRAME);
            let dt = WIN_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.vsync.pending.store(false, std::sync::atomic::Ordering::Release);
                        let now = qpc_now();
                        let elapsed = (now.saturating_sub(st.last_frame_qpc) as f64 / qpc_freq()) as f32;
                        st.last_frame_qpc = now;
                        return elapsed.clamp(0.001, 0.05);
                    }
                }
                0.016
            });
            render_and_schedule(hwnd, dt);
            LRESULT(0)
        }
        WM_TIMER => {
            let _sec = perf::enter_section(perf::SEC_TIMER_PERIODIC);
            let id = wparam.0;
            if id == TIMER_PERIODIC {
                perf::maybe_flush_window();
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            let check_power = st.last_power_check.elapsed() >= POWER_POLL_INTERVAL;
                            let check_refresh = st.anim_running
                                && st.last_refresh_check.elapsed() >= REFRESH_POLL_INTERVAL;
                            if check_power || check_refresh {
                                st.sync_pacing(hwnd, check_power, check_refresh);
                            }
                            let _sec_p = perf::enter_section(perf::SEC_PERIODIC_TICK);
                            st.app.periodic_tick();
                        }
                    }
                });
                render_and_schedule(hwnd, 0.0);
            }
            LRESULT(0)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                WIN_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.app.flush_pending_saves();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            WIN_STATE.with(|cell| {
                if let Ok(b) = cell.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        st.vsync.stop();
                    }
                }
            });
            drop_target::unregister(hwnd);
            let _ = KillTimer(Some(hwnd), TIMER_PERIODIC);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Default)]
struct Utf16Decoder {
    high: Option<u16>,
}

impl Utf16Decoder {
    fn push(&mut self, unit: u16) -> Option<char> {
        match unit {
            0xD800..=0xDBFF => {
                self.high = Some(unit);
                None
            }
            0xDC00..=0xDFFF => {
                let hi = self.high.take()?;
                let code = 0x10000 + (((hi as u32 - 0xD800) << 10) | (unit as u32 - 0xDC00));
                char::from_u32(code)
            }
            _ => {
                self.high = None;
                char::from_u32(unit as u32)
            }
        }
    }
}

fn should_handle_sys_key(vk: u32, alt: bool) -> bool {
    alt && (vk == 0x25 || vk == 0x27)
}

fn should_release_stuck_drag(has_capture: bool, primary_button_down: bool) -> bool {
    has_capture && !primary_button_down
}

#[cfg(test)]
mod batch1_input_tests {
    use super::{should_handle_sys_key, should_release_stuck_drag, Utf16Decoder};

    #[test]
    fn stuck_drag_releases_when_primary_button_is_up() {
        assert!(should_release_stuck_drag(true, false));
        assert!(!should_release_stuck_drag(true, true));
        assert!(!should_release_stuck_drag(false, false));
    }

    #[test]
    fn utf16_decoder_handles_surrogate_pairs_and_bmp() {
        let mut dec = Utf16Decoder::default();
        assert_eq!(dec.push(b'A' as u16), Some('A'));
        assert_eq!(dec.push(0xD83D), None);
        assert_eq!(dec.push(0xDE00), Some('😀'));
        assert_eq!(dec.push(0xDE00), None); // orphan low surrogate
        assert_eq!(dec.push(0xD83D), None);
        assert_eq!(dec.push(b'x' as u16), Some('x')); // interrupted surrogate clears high
    }

    #[test]
    fn sys_key_only_intercepts_alt_arrows() {
        assert!(should_handle_sys_key(0x25, true));
        assert!(should_handle_sys_key(0x27, true));
        assert!(!should_handle_sys_key(0x73, true)); // Alt+F4
        assert!(!should_handle_sys_key(0x20, true)); // Alt+Space
        assert!(!should_handle_sys_key(0x79, false)); // F10
    }

    #[test]
    fn power_status_maps_to_expected_pacing_mode() {
        use super::{power_mode_from_status, PowerMode};
        assert_eq!(power_mode_from_status(1, 1), PowerMode::Ac); // AC + charging/high
        assert_eq!(power_mode_from_status(1, 128), PowerMode::Ac); // AC + no battery
        assert_eq!(power_mode_from_status(0, 128), PowerMode::Ac); // desktop with no battery
        assert_eq!(power_mode_from_status(255, 255), PowerMode::Ac); // unknown
        assert_eq!(power_mode_from_status(255, 2), PowerMode::Ac); // unknown AC line
        assert_eq!(power_mode_from_status(0, 1), PowerMode::Battery); // battery high
        assert_eq!(power_mode_from_status(0, 2), PowerMode::Battery); // battery low
        assert_eq!(power_mode_from_status(0, 255), PowerMode::Battery); // offline, unknown flag
    }

    #[test]
    fn frame_divisor_is_even_on_battery_and_one_on_ac() {
        use super::{frame_divisor, DivisorPacer, PowerMode};
        for hz in [0.0, f64::NAN, 59.0, 60.0, 75.0, 90.0, 120.0, 144.0, 165.0, 240.0] {
            assert_eq!(frame_divisor(PowerMode::Ac, hz), 1, "ac hz={hz}");
        }
        let expected = [
            (0.0, 1),
            (f64::NAN, 1),
            (59.0, 1),
            (60.0, 1),
            (75.0, 1),
            (90.0, 1),
            (120.0, 2),
            (144.0, 2),
            (165.0, 2),
            (240.0, 4),
        ];
        for (hz, want) in expected {
            assert_eq!(frame_divisor(PowerMode::Battery, hz), want, "battery hz={hz}");
        }
        let mut p = DivisorPacer::new(2);
        let seq: Vec<bool> = (0..6).map(|_| p.on_vsync()).collect();
        assert_eq!(seq, vec![true, false, true, false, true, false]);
        let mut p4 = DivisorPacer::new(4);
        let seq4: Vec<bool> = (0..8).map(|_| p4.on_vsync()).collect();
        assert_eq!(seq4, vec![true, false, false, false, true, false, false, false]);
    }
}
