pub mod accent;
pub mod format;
pub mod fuzzy;
pub mod weather;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::audio_alarm::AlarmSound;

pub const TOOL_IDS: &[&str] = &[
    "overview", "media", "timer", "todos", "notes", "clipboard", "shelf", "ask", "convert",
    "trading", "usage", "weather", "system", "discord", "vault", "apps", "launchpad",
];

pub const DEFAULT_OFF: &[&str] = &["system", "discord", "trading", "vault"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPref {
    pub id: String,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenMode { Hover, Click }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HoverDelay { Fast, Normal, Patient }

impl HoverDelay {
    pub fn ms(self) -> u64 {
        match self {
            HoverDelay::Fast => 90,
            HoverDelay::Normal => 220,
            HoverDelay::Patient => 480,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TradingEnv { Live, Demo }

impl TradingEnv {
    pub fn as_str(self) -> &'static str {
        match self { TradingEnv::Live => "live", TradingEnv::Demo => "demo" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AskProvider { Openrouter, Openai, Anthropic, Custom }

impl AskProvider {
    pub const ALL: &'static [AskProvider] = &[
        AskProvider::Openrouter,
        AskProvider::Openai,
        AskProvider::Anthropic,
        AskProvider::Custom,
    ];
    pub fn id(self) -> &'static str {
        match self {
            AskProvider::Openrouter => "openrouter",
            AskProvider::Openai => "openai",
            AskProvider::Anthropic => "anthropic",
            AskProvider::Custom => "custom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            AskProvider::Openrouter => "OpenRouter",
            AskProvider::Openai => "ChatGPT",
            AskProvider::Anthropic => "Claude",
            AskProvider::Custom => "Custom",
        }
    }
    pub fn model_hint(self) -> &'static str {
        match self {
            AskProvider::Openrouter => "e.g. anthropic/claude-opus-5-5",
            AskProvider::Openai => "Model ID from OpenAI",
            AskProvider::Anthropic => "claude-opus-5-5",
            AskProvider::Custom => "e.g. grok-4.7",
        }
    }
    pub fn secret_name(self) -> &'static str {
        match self {
            AskProvider::Openrouter => "ai.openrouter",
            AskProvider::Openai => "ai.openai",
            AskProvider::Anthropic => "ai.anthropic",
            AskProvider::Custom => "ai.custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AskEffort { Low, Medium, High, Xhigh }

impl AskEffort {
    pub const ALL: &'static [AskEffort] = &[
        AskEffort::Low, AskEffort::Medium, AskEffort::High, AskEffort::Xhigh,
    ];
    pub fn id(self) -> &'static str {
        match self {
            AskEffort::Low => "low", AskEffort::Medium => "medium",
            AskEffort::High => "high", AskEffort::Xhigh => "xhigh",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            AskEffort::Low => "Low", AskEffort::Medium => "Medium",
            AskEffort::High => "High", AskEffort::Xhigh => "XHigh",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AskProviderConfig {
    pub model: String,
    pub effort: AskEffort,
    #[serde(default)]
    pub base_url: String,
}

impl Default for AskEffort {
    fn default() -> Self { AskEffort::Medium }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AskSettings {
    pub provider: AskProvider,
    pub configs: HashMap<String, AskProviderConfig>,
}

impl Default for AskSettings {
    fn default() -> Self {
        let mut configs = HashMap::new();
        configs.insert("openrouter".into(), AskProviderConfig::default());
        configs.insert("openai".into(), AskProviderConfig::default());
        configs.insert("anthropic".into(), AskProviderConfig {
            model: "claude-opus-5-5".into(),
            effort: AskEffort::Medium,
            base_url: String::new(),
        });
        configs.insert("custom".into(), AskProviderConfig::default());
        Self { provider: AskProvider::Custom, configs }
    }
}

impl AskSettings {
    pub fn config(&self, p: AskProvider) -> AskProviderConfig {
        self.configs.get(p.id()).cloned().unwrap_or_else(|| {
            if p == AskProvider::Anthropic {
                AskProviderConfig { model: "claude-opus-5-5".into(), effort: AskEffort::Medium, base_url: String::new() }
            } else {
                AskProviderConfig::default()
            }
        })
    }
    pub fn config_mut(&mut self, p: AskProvider) -> &mut AskProviderConfig {
        self.configs.entry(p.id().to_string()).or_default()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageSettings {
    pub claude: bool,
    pub codex: bool,
    pub gemini: bool,
    pub cursor: bool,
}

impl Default for UsageSettings {
    fn default() -> Self {
        Self { claude: true, codex: true, gemini: true, cursor: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherPlace {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub auto: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisibilityMode {
    #[serde(rename = "always")]
    Always,
    #[serde(rename = "hide-fullscreen")]
    HideFullscreen,
    #[serde(rename = "slim-fullscreen")]
    SlimFullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FocusStyle { Dim, Line }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdleStyle { Notch, Line }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DisplaySettings {
    pub visibility: VisibilityMode,
    pub monitor: Option<String>,
    pub offset: f64,
    pub focus_style: FocusStyle,
    pub idle_style: IdleStyle,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            visibility: VisibilityMode::Always,
            monitor: None,
            offset: 0.0,
            focus_style: FocusStyle::Dim,
            idle_style: IdleStyle::Notch,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GamingMode { Off, Fullscreen, On }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GamingSettings {
    pub mode: GamingMode,
}

impl Default for GamingSettings {
    fn default() -> Self { Self { mode: GamingMode::Off } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DesignMode { Classic, Techno }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordSettings {
    pub client_id: String,
}

impl Default for DiscordSettings {
    fn default() -> Self { Self { client_id: String::new() } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AlarmSettings {
    pub sound: AlarmSound,
    pub volume: f32,
    pub duration: i32, // 0 = 1x, 5/15/30 s, -1 = until stopped
}

impl Default for AlarmSettings {
    fn default() -> Self { Self { sound: AlarmSound::Chime, volume: 0.7, duration: 5 } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TempUnit { C, F }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockFormat {
    #[serde(rename = "24")]
    H24,
    #[serde(rename = "12")]
    H12,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UnitSettings {
    pub temp: TempUnit,
    pub clock: ClockFormat,
}

impl Default for UnitSettings {
    fn default() -> Self { region_units() }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PresentationSettings {
    pub manual: bool,
    pub auto: bool,
}

impl Default for PresentationSettings {
    fn default() -> Self { Self { manual: false, auto: true } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TradingSettings {
    pub env: TradingEnv,
}

impl Default for TradingSettings {
    fn default() -> Self { Self { env: TradingEnv::Live } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub open_mode: OpenMode,
    pub hover_delay: HoverDelay,
    pub tools: Vec<ToolPref>,
    pub trading: TradingSettings,
    pub usage: UsageSettings,
    pub ask: AskSettings,
    pub weather: Option<WeatherPlace>,
    pub display: DisplaySettings,
    pub gaming: GamingSettings,
    pub privacy_dots: bool,
    pub clock_while_music: bool,
    pub show_lyrics: bool,
    pub design: DesignMode,
    pub discord: DiscordSettings,
    pub alarm: AlarmSettings,
    pub units: UnitSettings,
    pub presentation: PresentationSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open_mode: OpenMode::Hover,
            hover_delay: HoverDelay::Normal,
            tools: TOOL_IDS
                .iter()
                .map(|id| ToolPref {
                    id: (*id).to_string(),
                    enabled: !DEFAULT_OFF.contains(id),
                })
                .collect(),
            trading: TradingSettings::default(),
            usage: UsageSettings::default(),
            ask: AskSettings::default(),
            weather: None,
            display: DisplaySettings::default(),
            gaming: GamingSettings::default(),
            privacy_dots: false,
            clock_while_music: false,
            show_lyrics: false,
            design: DesignMode::Classic,
            discord: DiscordSettings::default(),
            alarm: AlarmSettings::default(),
            units: region_units(),
            presentation: PresentationSettings::default(),
        }
    }
}

impl Settings {
    pub fn migrate(&mut self) {
        self.tools.retain(|t| TOOL_IDS.contains(&t.id.as_str()));
        for &id in TOOL_IDS {
            if !self.tools.iter().any(|t| t.id == id) {
                if id == "overview" {
                    self.tools.insert(0, ToolPref { id: id.into(), enabled: true });
                } else {
                    self.tools.push(ToolPref { id: id.into(), enabled: !DEFAULT_OFF.contains(&id) });
                }
            }
        }
        for p in AskProvider::ALL {
            self.ask.configs.entry(p.id().to_string()).or_insert_with(|| {
                if *p == AskProvider::Anthropic {
                    AskProviderConfig { model: "claude-opus-5-5".into(), effort: AskEffort::Medium, base_url: String::new() }
                } else {
                    AskProviderConfig::default()
                }
            });
        }
    }

    pub fn tool_enabled(&self, id: &str) -> bool {
        self.tools.iter().any(|t| t.id == id && t.enabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerMode { Focus, Break }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TimerState {
    pub mode: TimerMode,
    pub duration: u64,
    pub ends_at: Option<u64>, // epoch ms
    pub remaining: f64,     // seconds
    pub finished: bool,
    pub custom_focus: Option<u64>,
    pub custom_break: Option<u64>,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            mode: TimerMode::Focus,
            duration: 1500,
            ends_at: None,
            remaining: 1500.0,
            finished: false,
            custom_focus: None,
            custom_break: None,
        }
    }
}

impl TimerState {
    pub fn custom_for(&self, mode: TimerMode) -> Option<u64> {
        match mode {
            TimerMode::Focus => self.custom_focus,
            TimerMode::Break => self.custom_break,
        }
    }
    pub fn set_custom(&mut self, mode: TimerMode, val: Option<u64>) {
        match mode {
            TimerMode::Focus => self.custom_focus = val,
            TimerMode::Break => self.custom_break = val,
        }
    }
    pub fn live_remaining(&self) -> f64 {
        if let Some(ends) = self.ends_at {
            let now = now_ms();
            if ends <= now { 0.0 } else { (ends - now) as f64 / 1000.0 }
        } else {
            self.remaining
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub starred: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfItem {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub ext: String,
    pub size: u64,
    pub added_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedApp {
    pub id: String,
    pub name: String,
    pub target_path: String,
    pub lnk_path: String,
    pub kind: String, // "exe" | "lnk"
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchpadEntry {
    pub id: String,
    pub title: String,
    pub target: String,
    pub kind: String, // "exe" | "lnk" | "url"
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub created_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultGeneratorPrefs {
    pub length: usize,
    pub digits: bool,
    pub symbols: bool,
}

impl Default for VaultGeneratorPrefs {
    fn default() -> Self {
        Self { length: 20, digits: true, symbols: true }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub settings: Settings,
    pub focus_mode: bool,
    pub timer: TimerState,
    pub todos: Vec<TodoItem>,
    pub note: String,
    pub shelf: Vec<ShelfItem>,
    pub trading_range: String, // "1d" | "7d" | "30d" | "all"
    pub vault_generator: VaultGeneratorPrefs,
    pub apps_added: Vec<AddedApp>,
    pub apps_pinned: Vec<String>,
    pub apps_recent: Vec<String>,
    pub launchpad: Vec<LaunchpadEntry>,
}

impl PersistedState {
    fn file_path(dir: &PathBuf) -> PathBuf {
        dir.join("ui-state.json")
    }

    pub fn load(dir: &PathBuf) -> Self {
        let p = Self::file_path(dir);
        let mut s = match std::fs::read_to_string(&p) {
            Ok(raw) => match serde_json::from_str::<PersistedState>(&raw) {
                Ok(parsed) => parsed,
                Err(_) => {
                    let backup = dir.join("ui-state.corrupt.json");
                    if !raw.trim().is_empty() && !backup.exists() {
                        let _ = std::fs::write(&backup, raw);
                    }
                    PersistedState::default()
                }
            },
            Err(_) => PersistedState::default(),
        };
        s.settings.migrate();
        if !matches!(s.trading_range.as_str(), "1d" | "7d" | "30d" | "all") {
            s.trading_range = "1d".into();
        }
        s.vault_generator.length = s.vault_generator.length.clamp(8, 64);
        s
    }

    pub fn save(&self, dir: &PathBuf) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let p = Self::file_path(dir);
        let tmp = dir.join("ui-state.tmp");
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod batch4_serde_default_tests {
    use super::*;

    #[test]
    fn nested_structs_default_from_minimal_json() {
        let raw = r#"{
            "settings": {
                "ask": {},
                "display": {},
                "gaming": {},
                "discord": {},
                "alarm": {},
                "units": {},
                "presentation": {},
                "trading": {},
                "usage": {}
            },
            "vault_generator": {}
        }"#;
        let parsed: PersistedState = serde_json::from_str(raw).expect("minimal nested JSON must parse");
        assert_eq!(parsed.vault_generator.length, 20);
        assert!(parsed.settings.usage.claude);
        assert!(parsed.settings.presentation.auto);
    }
}

pub fn new_uuid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let t = now_ms();
    let s = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{t:x}-{s:x}-{:x}", std::process::id())
}

fn region_units() -> UnitSettings {
    #[cfg(windows)]
    unsafe {
        use windows::core::PCWSTR;
        use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultLocaleName, LOCALE_ITIME, LOCALE_SISO3166CTRYNAME};
        let mut loc = [0u16; 85];
        let mut region = String::new();
        let mut is_24 = true;
        if GetUserDefaultLocaleName(&mut loc) > 0 {
            let mut country = [0u16; 16];
            let n = GetLocaleInfoEx(PCWSTR(loc.as_ptr()), LOCALE_SISO3166CTRYNAME, Some(&mut country));
            if n > 1 {
                region = String::from_utf16_lossy(&country[..(n as usize - 1)]);
            }
            let mut tbuf = [0u16; 8];
            let n2 = GetLocaleInfoEx(PCWSTR(loc.as_ptr()), LOCALE_ITIME, Some(&mut tbuf));
            if n2 > 1 {
                let s = String::from_utf16_lossy(&tbuf[..(n2 as usize - 1)]);
                is_24 = s.trim() == "1";
            }
        }
        let temp = if matches!(region.as_str(), "US" | "LR" | "MM" | "BS" | "BZ" | "KY" | "PW" | "FM" | "MH") {
            TempUnit::F
        } else {
            TempUnit::C
        };
        let clock = if is_24 { ClockFormat::H24 } else { ClockFormat::H12 };
        return UnitSettings { temp, clock };
    }
    #[cfg(not(windows))]
    UnitSettings { temp: TempUnit::C, clock: ClockFormat::H24 }
}
