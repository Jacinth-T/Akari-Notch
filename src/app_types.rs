use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::backend::{
    apps, clipboard, controls, convert, discord, display, lyrics, media, mixer, privacy, system,
    trading, usage, vault,
};
use crate::gfx::IconId;
use crate::state::weather::{Forecast, PlaceCandidate};
use crate::ui::text_edit::TextBuffer;

pub const HEADER_HEIGHT: f32 = 32.0;
pub const DOCK_HEIGHT: f32 = 48.0;
pub const PADDING: f32 = 16.0;
pub const CLOSED_SCALE: f32 = 0.9;
pub const MAX_SIZE: (f32, f32) = (740.0, 540.0);

#[derive(Clone, Copy, Debug)]
pub struct NotchGeometry {
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub ear: f32,
}

const fn scale_geom(w: f32, h: f32, r: f32, ear: f32, s: f32) -> NotchGeometry {
    NotchGeometry {
        w: (w * s * 10.0) / 10.0,
        h: (h * s * 10.0) / 10.0,
        r: (r * s * 10.0) / 10.0,
        ear: (ear * s * 10.0) / 10.0,
    }
}

pub const GEOM_CLOSED: NotchGeometry = scale_geom(188.0, 30.0, 10.0, 6.0, CLOSED_SCALE);
pub const GEOM_PEEK: NotchGeometry = scale_geom(204.0, 34.0, 12.0, 7.0, CLOSED_SCALE);
pub const GEOM_LIVE: NotchGeometry = NotchGeometry { w: 284.0, h: 30.0, r: 10.0, ear: 6.0 };
pub const GEOM_GAMING: NotchGeometry = NotchGeometry { w: 436.0, h: 30.0, r: 10.0, ear: 6.0 };
pub const GEOM_LINE: NotchGeometry = NotchGeometry { w: 150.0, h: 5.0, r: 2.5, ear: 3.0 };
pub const GEOM_LINE_PEEK: NotchGeometry = NotchGeometry { w: 166.0, h: 7.0, r: 3.5, ear: 3.5 };

pub fn open_geometry(w: f32, h: f32) -> NotchGeometry {
    NotchGeometry { w, h, r: 30.0, ear: 14.0 }
}

pub struct TabDef {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: IconId,
    pub w: f32,
    pub h: f32,
}

pub const TABS: &[TabDef] = &[
    TabDef { id: "overview", label: "Overview", icon: IconId::SquaresFour, w: 520.0, h: 252.0 },
    TabDef { id: "media", label: "Now Playing", icon: IconId::MusicNotesSimple, w: 520.0, h: 212.0 },
    TabDef { id: "timer", label: "Timer", icon: IconId::Timer, w: 520.0, h: 192.0 },
    TabDef { id: "todos", label: "To-Dos", icon: IconId::CheckCircle, w: 520.0, h: 276.0 },
    TabDef { id: "notes", label: "Note", icon: IconId::NotePencil, w: 520.0, h: 260.0 },
    TabDef { id: "clipboard", label: "Clipboard", icon: IconId::ClipboardText, w: 600.0, h: 236.0 },
    TabDef { id: "shelf", label: "Shelf", icon: IconId::Tray, w: 560.0, h: 236.0 },
    TabDef { id: "ask", label: "Ask", icon: IconId::Sparkle, w: 560.0, h: 440.0 },
    TabDef { id: "convert", label: "Converter", icon: IconId::ArrowsLeftRight, w: 520.0, h: 290.0 },
    TabDef { id: "trading", label: "Portfolio", icon: IconId::Depot, w: 560.0, h: 380.0 },
    TabDef { id: "usage", label: "AI Usage", icon: IconId::Gauge, w: 600.0, h: 320.0 },
    TabDef { id: "weather", label: "Weather", icon: IconId::CloudSun, w: 520.0, h: 250.0 },
    TabDef { id: "system", label: "Hardware", icon: IconId::Cpu, w: 600.0, h: 248.0 },
    TabDef { id: "discord", label: "Discord", icon: IconId::DiscordLogo, w: 520.0, h: 210.0 },
    TabDef { id: "vault", label: "Vault", icon: IconId::Vault, w: 560.0, h: 324.0 },
    TabDef { id: "apps", label: "Apps", icon: IconId::AppWindow, w: 520.0, h: 380.0 },
    TabDef { id: "launchpad", label: "Launchpad", icon: IconId::DotsNine, w: 520.0, h: 380.0 },
];

pub const SETTINGS_TAB: TabDef = TabDef {
    id: "settings",
    label: "Settings",
    icon: IconId::GearSix,
    w: 600.0,
    h: 440.0,
};

pub fn find_tab(id: &str) -> &'static TabDef {
    if id == "settings" {
        return &SETTINGS_TAB;
    }
    TABS.iter().find(|t| t.id == id).unwrap_or(&TABS[0])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchStatus {
    Closed,
    Peek,
    Open,
}

#[derive(Clone, Debug)]
pub struct MediaUiState {
    pub np: Option<media::NowPlaying>,
    pub received_at: Instant,
    pub seek_guard_until: Option<Instant>,
    pub held_artwork: Option<String>,
    pub art_hold_until: Option<Instant>,
    pub accent_rgb: [f32; 3],
    pub eq_levels: [f32; 4],
    pub eq_values: [f32; 4],
    pub eq_last_at: Option<Instant>,
    pub eq_quiet: f32,
    pub eq_enabled: bool,
    pub mixer_open: bool,
    pub mixer_apps: Vec<mixer::AppVolume>,
    pub mixer_loading: bool,
    pub mixer_timed_out: bool,
    pub mixer_in_flight_since: Option<Instant>,
    pub mixer_req_gen: u64,
    pub system_vol: Option<controls::Volume>,
    pub scrubbing: bool,
    pub scrub_ratio: f32,
    pub lyrics_key: String,
    pub lyrics: Option<Vec<lyrics::LyricLine>>,
    pub lyrics_gen: u64,
    pub lyric_active_idx: isize,
    pub lyric_prev_text: String,
    pub lyric_roll_t: f32,
    pub lyric_line_started_at: Instant,
    pub marquee_offset: f32,
    pub title_marquee_offset: f32,
}

impl Default for MediaUiState {
    fn default() -> Self {
        Self {
            np: None,
            received_at: Instant::now(),
            seek_guard_until: None,
            held_artwork: None,
            art_hold_until: None,
            accent_rgb: [1.0, 1.0, 1.0],
            eq_levels: [0.0; 4],
            eq_values: [0.24; 4],
            eq_last_at: None,
            eq_quiet: 0.0,
            eq_enabled: false,
            mixer_open: false,
            mixer_apps: Vec::new(),
            mixer_loading: false,
            mixer_timed_out: false,
            mixer_in_flight_since: None,
            mixer_req_gen: 0,
            system_vol: None,
            scrubbing: false,
            scrub_ratio: 0.0,
            lyrics_key: String::new(),
            lyrics: None,
            lyrics_gen: 0,
            lyric_active_idx: -1,
            lyric_prev_text: String::new(),
            lyric_roll_t: 1.0,
            lyric_line_started_at: Instant::now(),
            marquee_offset: 0.0,
            title_marquee_offset: 0.0,
        }
    }
}

impl MediaUiState {
    pub fn live_position(&self) -> f64 {
        let Some(np) = &self.np else { return 0.0 };
        if !np.is_playing {
            return np.position;
        }
        let pos = np.position + self.received_at.elapsed().as_secs_f64();
        if np.duration > 0.0 { pos.min(np.duration) } else { pos }
    }
}

#[derive(Default)]
pub struct OverviewUiState {
    pub focus: Option<controls::Focus>,
    pub volume: Option<controls::Volume>,
    pub dragging_vol: bool,
}

pub struct TimerUiState {
    pub ringing: bool,
    pub editing_custom: bool,
    pub custom_input: TextBuffer,
}

impl Default for TimerUiState {
    fn default() -> Self {
        let mut custom_input = TextBuffer::default();
        custom_input.digits_only = true;
        custom_input.max_len = Some(3);
        Self { ringing: false, editing_custom: false, custom_input }
    }
}

#[derive(Default)]
pub struct TodosUiState {
    pub draft: TextBuffer,
    pub scroll: f32,
}

#[derive(Default)]
pub struct NotesUiState {
    pub buffer: TextBuffer,
    pub saved_until: Option<Instant>,
    pub dirty_save_at: Option<Instant>,
}

pub struct ClipboardUiState {
    pub items: Vec<clipboard::ClipItem>,
    pub filter: String, // "all" | "text" | "link" | "image" | "files"
    pub scroll_x: f32,
    pub copied_id: Option<(u64, Instant)>,
    pub preview_id: Option<u64>,
    pub preview: Option<clipboard::Preview>,
    pub preview_w: f32,
    pub preview_h: f32,
}

impl Default for ClipboardUiState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            filter: "all".into(),
            scroll_x: 0.0,
            copied_id: None,
            preview_id: None,
            preview: None,
            preview_w: 0.0,
            preview_h: 0.0,
        }
    }
}

#[derive(Default)]
pub struct ShelfUiState {
    pub scroll_x: f32,
    pub copied_key: Option<(String, Instant)>,
    pub nothing_flash_until: Option<Instant>,
    pub previews: HashMap<String, Option<String>>,
    pub preview_loading: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub is_user: bool,
    pub content: String,
}

#[derive(Default)]
pub struct AskUiState {
    pub messages: Vec<ChatMessage>,
    pub draft: TextBuffer,
    pub streaming_id: Option<String>,
    pub error: Option<String>,
    pub scroll_y: f32,
    pub copied_msg: Option<(usize, Instant)>,
}

pub struct ConvertUiState {
    pub units_mode: bool,
    pub files: Vec<convert::FileInfo>,
    pub ffmpeg: bool,
    pub target: Option<String>,
    pub size: u32, // 0, 2048, 1024, 512
    pub quality: f32,
    pub busy: bool,
    pub results: Option<Vec<convert::Converted>>,
    pub scroll_y: f32,
    pub nothing_flash_until: Option<Instant>,
    // Units
    pub unit_cat: String, // "length" | "mass" | "temp" | "volume" | "speed"
    pub unit_from: String,
    pub unit_to: String,
    pub unit_input: TextBuffer,
}

impl Default for ConvertUiState {
    fn default() -> Self {
        Self {
            units_mode: false,
            files: Vec::new(),
            ffmpeg: false,
            target: None,
            size: 0,
            quality: 85.0,
            busy: false,
            results: None,
            scroll_y: 0.0,
            nothing_flash_until: None,
            unit_cat: "length".into(),
            unit_from: "cm".into(),
            unit_to: "in".into(),
            unit_input: TextBuffer::new("100"),
        }
    }
}

#[derive(Default)]
pub struct TradingUiState {
    pub data: Option<trading::TradingData>,
    pub loading: bool,
    pub error: Option<String>,
    pub updated_at_ms: Option<u64>,
    pub scroll_y: f32,
}

#[derive(Default)]
pub struct UsageUiState {
    pub providers: Vec<usage::Provider>,
    pub loading: bool,
    pub scroll_x: f32,
}

#[derive(Default)]
pub struct WeatherUiState {
    pub forecast: Option<Forecast>,
    pub forecast_key: String,
    pub forecast_at: Option<Instant>,
    pub error: bool,
    pub searching: bool,
    pub locating: bool,
    pub detect_failed: bool,
    pub query: TextBuffer,
    pub results: Vec<PlaceCandidate>,
    pub search_gen: u64,
    pub search_due_at: Option<Instant>,
}

pub struct SystemUiState {
    pub stats: Option<system::Stats>,
    pub hist_cpu: Vec<f32>,
    pub hist_mem: Vec<f32>,
    pub hist_gpu: Vec<f32>,
    pub hist_ping: Vec<f32>,
    pub last_stats_at: Option<Instant>,
    pub tick: u64,
    pub fps: Option<f64>,
    pub fps_error: Option<String>,
    pub fullscreen: bool,
    pub privacy: privacy::Privacy,
    pub privacy_snoozed: bool,
}

impl Default for SystemUiState {
    fn default() -> Self {
        Self {
            stats: None,
            hist_cpu: Vec::new(),
            hist_mem: Vec::new(),
            hist_gpu: Vec::new(),
            hist_ping: Vec::new(),
            last_stats_at: None,
            tick: 0,
            fps: None,
            fps_error: None,
            fullscreen: false,
            privacy: privacy::Privacy { mic: false, camera: false, screen: false },
            privacy_snoozed: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultScreen {
    List,
    Setup1,
    Setup2,
    Hello,
    Pin,
    PasswordForm,
    TotpForm,
}

pub struct VaultUiState {
    pub status: Option<vault::Status>,
    pub totp_tab: bool,
    pub screen: VaultScreen,
    pub search: TextBuffer,
    pub scroll_y: f32,
    pub pin_input: TextBuffer,
    pub pin_setup_first: String,
    pub pin_error: Option<String>,
    pub pin_wait_secs: u64,
    pub pin_tick_at: Option<Instant>,
    pub hello_waiting: bool,
    pub hello_error: Option<String>,
    pub hello_supported: bool,
    pub pending_retry: Option<VaultRetry>,
    pub notice: Option<(String, Instant)>,
    pub feedback: Option<(String, String, Instant)>, // (id, text, until)
    pub revealed: HashMap<String, (String, Instant)>,
    pub codes: HashMap<String, vault::Code>,
    pub next_codes_at: Option<Instant>,
    pub confirm_delete_id: Option<(String, Instant)>,
    pub confirm_reset_at: Option<Instant>,
    pub confirm_reset_sticky: bool, // unreadable screen has no timeout
    // Password form
    pub pw_edit_id: Option<String>,
    pub pw_name: TextBuffer,
    pub pw_user: TextBuffer,
    pub pw_secret: TextBuffer,
    pub pw_generated: bool,
    pub pw_show_secret: bool,
    // TOTP form
    pub totp_name: TextBuffer,
    pub totp_account: TextBuffer,
    pub totp_secret: TextBuffer,
    pub totp_show_secret: bool,
    pub totp_scan: Option<vault::Scan>,
    pub totp_scan_err: Option<String>,
    pub totp_busy: bool,
    // Settings inline PIN change flow
    pub settings_pin_step: Option<VaultSettingsPinStep>,
    pub settings_pin_notice: Option<String>,
    pub settings_pin_first: String,
    pub settings_confirm_reset_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultSettingsPinStep {
    Unlock,
    NewPin,
    ConfirmPin,
}

#[derive(Clone, Debug)]
pub enum VaultRetry {
    Reveal(String),
    Copy(String, String),
    Edit(String),
    Delete(String),
    SavePassword,
    SaveTotp,
    ToggleOptions { pin_pw: bool, pin_totp: bool },
    SettingsChangePin,
    SettingsHelloEnable,
    SettingsHelloDisable,
    ToggleUnlock,
}

impl Default for VaultUiState {
    fn default() -> Self {
        let mut pin_input = TextBuffer::default();
        pin_input.digits_only = true;
        pin_input.max_len = Some(4);
        Self {
            status: None,
            totp_tab: false,
            screen: VaultScreen::List,
            search: TextBuffer::default(),
            scroll_y: 0.0,
            pin_input,
            pin_setup_first: String::new(),
            pin_error: None,
            pin_wait_secs: 0,
            pin_tick_at: None,
            hello_waiting: false,
            hello_error: None,
            hello_supported: false,
            pending_retry: None,
            notice: None,
            feedback: None,
            revealed: HashMap::new(),
            codes: HashMap::new(),
            next_codes_at: None,
            confirm_delete_id: None,
            confirm_reset_at: None,
            confirm_reset_sticky: false,
            pw_edit_id: None,
            pw_name: TextBuffer::default(),
            pw_user: TextBuffer::default(),
            pw_secret: TextBuffer::default(),
            pw_generated: false,
            pw_show_secret: false,
            totp_name: TextBuffer::default(),
            totp_account: TextBuffer::default(),
            totp_secret: TextBuffer::default(),
            totp_show_secret: false,
            totp_scan: None,
            totp_scan_err: None,
            totp_busy: false,
            settings_pin_step: None,
            settings_pin_notice: None,
            settings_pin_first: String::new(),
            settings_confirm_reset_at: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MergedApp {
    pub id: String,
    pub name: String,
    pub target_path: String,
    pub lnk_path: String,
    pub kind: String, // "exe" | "lnk"
    pub is_added: bool,
    pub available: bool,
}

#[derive(Default)]
pub struct AppsUiState {
    pub indexed: Vec<apps::AppEntry>,
    pub unavailable_ids: HashSet<String>,
    pub query: TextBuffer,
    pub selected_idx: usize,
    pub scroll_y: f32,
    pub picking: bool,
    pub notice: Option<(String, Instant)>,
    pub icons: HashMap<String, Option<String>>,
    pub icon_in_flight: HashSet<String>,
    pub last_refresh_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct LpDragState {
    pub id: String,
    pub orig_ids: Vec<String>,
    pub draft_ids: Vec<String>,
    pub start_x: f32,
    pub start_y: f32,
    pub cur_x: f32,
    pub cur_y: f32,
    pub active: bool,
    pub tile_x: f32,
    pub tile_y: f32,
    pub tile_w: f32,
    pub tile_h: f32,
}

pub struct LaunchpadUiState {
    pub unavailable_ids: HashSet<String>,
    pub notice: Option<(String, Instant)>,
    pub scroll_y: f32,
    pub form_open: bool,
    pub edit_id: Option<String>,
    pub f_title: TextBuffer,
    pub f_target: TextBuffer,
    pub f_group: TextBuffer,
    pub f_icon: Option<String>,
    pub f_icon_label: String,
    pub f_source_app_id: Option<String>,
    pub f_error: Option<String>,
    pub f_target_status: String, // "idle" | "checking" | "valid" | "missing" | "unsupported"
    pub f_target_check_at: Option<Instant>,
    pub f_suggestions_open: bool,
    pub f_picking: bool,
    pub f_submitting: bool,
    pub drag: Option<LpDragState>,
    pub just_dragged: bool,
}

impl Default for LaunchpadUiState {
    fn default() -> Self {
        Self {
            unavailable_ids: HashSet::new(),
            notice: None,
            scroll_y: 0.0,
            form_open: false,
            edit_id: None,
            f_title: TextBuffer::default(),
            f_target: TextBuffer::default(),
            f_group: TextBuffer::default(),
            f_icon: None,
            f_icon_label: String::new(),
            f_source_app_id: None,
            f_error: None,
            f_target_status: "idle".into(),
            f_target_check_at: None,
            f_suggestions_open: false,
            f_picking: false,
            f_submitting: false,
            drag: None,
            just_dragged: false,
        }
    }
}

pub struct SettingsUiState {
    pub page: String, // "general" | "display" | "tools" | "options" | "ai" | "accounts"
    pub scroll_y: f32,
    pub autostart: bool,
    pub monitors: Vec<display::MonitorInfo>,
    pub fps_unlock_state: String, // "idle" | "busy" | "ok" | "relogin" | "cancelled" | "failed"
    pub weather_searching: bool,
    pub alarm_preview_until: Option<Instant>,
    pub discord_client_id: TextBuffer,
    pub ask_base_url: TextBuffer,
    pub ask_model: TextBuffer,
    pub secret_has: HashMap<String, bool>,
    pub secret_buf: HashMap<String, TextBuffer>,
    pub secret_reveal: HashSet<String>,
    pub secret_saved_until: HashMap<String, Instant>,
    pub tool_drag_id: Option<String>,
    pub tool_drag_y: f32,
    pub tool_drag_start_y: f32,
    pub tool_drag_moved: bool,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            page: "general".into(),
            scroll_y: 0.0,
            autostart: false,
            monitors: Vec::new(),
            fps_unlock_state: "idle".into(),
            weather_searching: false,
            alarm_preview_until: None,
            discord_client_id: TextBuffer::default(),
            ask_base_url: TextBuffer::default(),
            ask_model: TextBuffer::default(),
            secret_has: HashMap::new(),
            secret_buf: HashMap::new(),
            secret_reveal: HashSet::new(),
            secret_saved_until: HashMap::new(),
            tool_drag_id: None,
            tool_drag_y: 0.0,
            tool_drag_start_y: 0.0,
            tool_drag_moved: false,
        }
    }
}

pub struct AppSnapshots {
    pub discord: discord::Snapshot,
}

impl Default for AppSnapshots {
    fn default() -> Self {
        Self {
            discord: discord::Snapshot {
                status: "off".into(),
                error: None,
                call: None,
            },
        }
    }
}
