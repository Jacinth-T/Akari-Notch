use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::runtime::Runtime;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::backend::{
    ai, apps, audio, clipboard, discord, display, hit_test, lyrics, media, mixer, system, trading,
    usage, vault,
};

pub const WM_APP_EVENT: u32 = 0x8000 + 101;
pub const WM_APP_OPEN: u32 = 0x8000 + 102;
pub const WM_APP_TRAY: u32 = 0x8000 + 103;

pub type UiTask = Box<dyn FnOnce(&mut crate::app::App) + Send>;

pub enum AppEvent {
    AiDelta { id: String, text: String },
    AudioLevels([f32; 4]),
    ClipboardUpdate(Vec<clipboard::ClipItem>),
    DiscordState(discord::Snapshot),
    Fullscreen(bool),
    Drop(Vec<String>),
    DragHover(bool),
    FocusExit,
    Hover(bool),
    MediaUpdate(Option<media::NowPlaying>),
    Open(Option<String>),
    Shortcut,
    FocusSet(bool),
    TrayQuit,
    TrayAutostart(bool),
    UiTask(UiTask),
}

pub struct AppContext {
    pub hwnd: AtomicIsize,
    pub app_data_dir: PathBuf,
    pub rt: Runtime,
    event_tx: Mutex<std::sync::mpsc::Sender<AppEvent>>,
    pub ai: ai::AiState,
    pub apps: apps::AppsState,
    pub audio: audio::AudioState,
    pub clipboard: clipboard::ClipboardState,
    pub discord: discord::DiscordState,
    pub display: display::DisplayState,
    pub hit_test: hit_test::HitState,
    pub lyrics: lyrics::LyricsState,
    pub media: media::MediaState,
    pub mixer: mixer::MixerState,
    pub system: system::SystemState,
    pub trading: trading::TradingState,
    pub usage: usage::UsageState,
    pub vault: vault::VaultState,
}

impl AppContext {
    pub fn new(event_tx: std::sync::mpsc::Sender<AppEvent>) -> Arc<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("notch-rt")
            .enable_all()
            .build()
            .expect("create tokio runtime");

        let app_data_dir = resolve_app_data_dir();
        let _ = std::fs::create_dir_all(&app_data_dir);

        Arc::new(Self {
            hwnd: AtomicIsize::new(0),
            app_data_dir,
            rt,
            event_tx: Mutex::new(event_tx),
            ai: ai::AiState::default(),
            apps: apps::AppsState::default(),
            audio: audio::AudioState::default(),
            clipboard: clipboard::ClipboardState::default(),
            discord: discord::DiscordState::default(),
            display: display::DisplayState::default(),
            hit_test: hit_test::HitState::default(),
            lyrics: lyrics::LyricsState::default(),
            media: media::MediaState::default(),
            mixer: mixer::MixerState::default(),
            system: system::SystemState::default(),
            trading: trading::TradingState::default(),
            usage: usage::UsageState::default(),
            vault: vault::VaultState::default(),
        })
    }

    pub fn set_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn hwnd(&self) -> Option<HWND> {
        let v = self.hwnd.load(Ordering::Acquire);
        if v == 0 {
            None
        } else {
            Some(HWND(v as *mut _))
        }
    }

    pub fn emit(&self, ev: AppEvent) {
        if let Ok(tx) = self.event_tx.lock() {
            let _ = tx.send(ev);
        }
        if let Some(hwnd) = self.hwnd() {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn dispatch<F>(&self, f: F)
    where
        F: FnOnce(&mut crate::app::App) + Send + 'static,
    {
        self.emit(AppEvent::UiTask(Box::new(f)));
    }

    pub fn spawn_async<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.rt.spawn(fut);
    }

    /// Runs a shell/UI COM closure on a fresh dedicated STA thread (avoids RPC_E_CHANGED_MODE).
    pub fn spawn_sta<F>(&self, name: &str, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let _ = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(f);
    }

    pub fn data_dir(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.app_data_dir).map_err(|e| e.to_string())?;
        Ok(self.app_data_dir.clone())
    }
}

/// Preserves exact Tauri app_data_dir (%APPDATA%\com.akito.akarinotch) for seamless vault/cache compatibility.
pub fn resolve_app_data_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("com.akito.akarinotch");
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Akari Notch");
    }
    std::env::temp_dir().join("Akari Notch")
}
