use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use crate::app_ctx::{AppContext, AppEvent};
use crate::app_types::{
    find_tab, open_geometry, AppSnapshots, AppsUiState, AskUiState, ChatMessage, ClipboardUiState,
    ConvertUiState, LaunchpadUiState, LpDragState, MediaUiState, MergedApp, NotchGeometry,
    NotchStatus, OverviewUiState, SettingsUiState, ShelfUiState, SystemUiState, TabDef,
    TimerUiState, TodosUiState, NotesUiState, TradingUiState, UsageUiState, VaultRetry,
    VaultScreen, VaultSettingsPinStep, VaultUiState, WeatherUiState, GEOM_CLOSED, GEOM_GAMING,
    GEOM_LINE, GEOM_LINE_PEEK, GEOM_LIVE, GEOM_PEEK, TABS,
};
use crate::audio_alarm;
use crate::backend::{
    ai, apps, audio, clipboard, controls, convert, discord, display, fps, hit_test, lyrics, media,
    mixer, privacy, secrets, system, trading, usage, vault,
};
use crate::gfx::motion::{
    ColorTween, ShakeAnim, SpringVal, TweenVal, CONTENT_ENTER_DELAY, CONTENT_ENTER_DUR,
    CONTENT_EXIT_DUR, FADE_DUR, LYRICS_ROLL_DUR, SPRING_CLOSE, SPRING_MORPH, SPRING_OPEN,
    SPRING_PEEK,
};
use crate::gfx::{IconId, Rect};
use crate::platform::autostart;
use crate::state::accent::AccentCache;
use crate::state::format;
use crate::state::fuzzy::{normalize_app_path, score_app};
use crate::state::weather::{CurrentWeather, DailyForecast, Forecast, PlaceCandidate};
use crate::state::{
    now_ms, new_uuid, AddedApp, ClockFormat, DesignMode, FocusStyle, GamingMode,
    IdleStyle, LaunchpadEntry, OpenMode, PersistedState, ShelfItem, TimerMode, TodoItem,
    VisibilityMode, WeatherPlace,
};
use crate::ui::text_edit::TextBuffer;
use crate::ui::{
    Action, ContextMenuItem, ContextMenuPopup, CursorKind, HitKind, SelectOption, SelectPopup,
    SliderTarget, UiFrame,
};

const LEAVE_GRACE: Duration = Duration::from_millis(180);
const RESUME_WINDOW: Duration = Duration::from_secs(60);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
const KNOWN_SECRETS: &[&str] = &[
    "t212.key",
    "t212.secret",
    "ai.anthropic",
    "ai.openai",
    "ai.openrouter",
    "ai.custom",
    "discord.secret",
    "discord.token",
];

#[derive(Clone, Debug)]
pub struct TooltipState {
    pub id: String,
    pub text: String,
    pub rect: Rect,
    pub since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooltipDecision {
    HideAndClear,
    Wait,
    Show,
}

pub fn tooltip_decision(
    status_open: bool,
    focus_mode: bool,
    anchor_present: bool,
    elapsed_ms: u128,
) -> TooltipDecision {
    if !status_open || focus_mode || !anchor_present {
        TooltipDecision::HideAndClear
    } else if elapsed_ms >= 520 {
        TooltipDecision::Show
    } else {
        TooltipDecision::Wait
    }
}

pub struct App {
    pub ctx: Arc<AppContext>,
    pub persisted: PersistedState,
    pub ui: UiFrame,

    // Shell state
    pub status: NotchStatus,
    pub active_tab: String,
    pub prev_tab: String,
    pub pinned: bool,
    pub dragging_window: bool,
    pub drag_hovering: bool,
    pub opened_by_drag: bool,
    pub file_tool: String, // "convert" | "shelf"
    pub current_hit_rect: Rect,
    pub sticky_min_h: Option<f32>,
    pub last_cursor: CursorKind,
    pub needs_render: bool,
    pub quit_requested: bool,

    // Timers / interaction tracking
    pub hover_open_due: Option<Instant>,
    pub leave_close_due: Option<Instant>,
    pub closed_at: Option<Instant>,
    pub tooltip_state: Option<TooltipState>,
    pub last_hovered_id: Option<String>,
    pub note_save_due: Option<Instant>,
    pub caret_blink_at: Instant,
    pub lp_drag_pending: Option<LpDragState>,
    pub active_slider: Option<(String, Rect, f32, f32, f32, SliderTarget)>,
    pub win_drag_start_cursor: Option<(i32, i32)>,
    pub win_drag_start_offset: f64,
    pub win_drag_last_offset: f64,
    pub win_drag_moved: bool,
    pub triple_click: hit_test::ClickState,
    pub tool_drag_orig: Vec<crate::state::ToolPref>,
    pub tool_drag_row_h: f32,
    pub tool_drag_origin_y: f32,
    pub saved_foreground: Option<HWND>,
    pub has_kb_focus: bool,
    pub cursor_inside: bool,

    // Periodic poll timestamps
    pub last_sys_poll: Instant,
    pub last_privacy_poll: Instant,
    pub last_fps_poll: Instant,
    pub last_mixer_poll: Instant,
    pub last_controls_poll: Instant,
    pub volume_in_flight: bool,
    pub last_weather_poll: Instant,
    pub last_trading_poll: Instant,
    pub last_usage_poll: Instant,
    pub last_minute: (u16, u16),
    pub last_timer_sec: i64,
    pub last_eq_tick: Instant,
    pub last_lyric_check: Instant,
    pub last_vault_hello_check: bool,
    pub weather_detect_started: bool,

    // Visual animation springs & tweens
    pub shape_w: SpringVal,
    pub shape_h: SpringVal,
    pub shape_r: SpringVal,
    pub shape_ear: SpringVal,
    pub shadow_op: TweenVal,
    pub open_op: TweenVal,
    pub pin_shake: ShakeAnim,
    pub pin_shake_offset: f32,
    pub accent_tween: ColorTween,
    pub accent_cache: AccentCache,

    // Portaled popups
    pub select_popup: Option<SelectPopup>,
    pub context_menu: Option<ContextMenuPopup>,

    // Per-view states
    pub overview: OverviewUiState,
    pub media: MediaUiState,
    pub timer: TimerUiState,
    pub todos: TodosUiState,
    pub notes: NotesUiState,
    pub clipboard: ClipboardUiState,
    pub shelf: ShelfUiState,
    pub ask: AskUiState,
    pub convert: ConvertUiState,
    pub trading: TradingUiState,
    pub usage: UsageUiState,
    pub weather: WeatherUiState,
    pub system: SystemUiState,
    pub vault: VaultUiState,
    pub apps: AppsUiState,
    pub launchpad: LaunchpadUiState,
    pub settings_ui: SettingsUiState,
    pub snapshots: AppSnapshots,

    // Showcase / headless capture flag
    pub showcase_mode: bool,
    pub last_hit_sent: (i32, i32, i32, i32),
    pub last_pinned_sent: Option<bool>,
    pub last_passthrough_sent: Option<bool>,
    pub last_eq_wanted: Option<bool>,
}

impl App {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        let persisted = PersistedState::load(&ctx.app_data_dir);
        let init_tab = persisted
            .settings
            .tools
            .iter()
            .find(|t| t.enabled)
            .map(|t| t.id.clone())
            .unwrap_or_else(|| "overview".into());

        let mut notes = NotesUiState::default();
        notes.buffer = TextBuffer::new(&persisted.note);
        notes.buffer.multiline = true;

        let mut settings_ui = SettingsUiState::default();
        settings_ui.autostart = autostart::is_enabled();
        settings_ui.discord_client_id = TextBuffer::new(&persisted.settings.discord.client_id);
        let ask_cfg = persisted.settings.ask.config(persisted.settings.ask.provider);
        settings_ui.ask_base_url = TextBuffer::new(&ask_cfg.base_url);
        settings_ui.ask_model = TextBuffer::new(&ask_cfg.model);
        for &sec in KNOWN_SECRETS {
            settings_ui
                .secret_has
                .insert(sec.to_string(), secrets::secret_has(sec.to_string()));
        }

        let init_g = GEOM_CLOSED;
        let now = Instant::now();
        let mut app = Self {
            ctx,
            persisted,
            ui: UiFrame::default(),
            status: NotchStatus::Closed,
            active_tab: init_tab.clone(),
            prev_tab: init_tab,
            pinned: false,
            dragging_window: false,
            drag_hovering: false,
            opened_by_drag: false,
            file_tool: "convert".into(),
            current_hit_rect: Rect::new((760.0 - init_g.w) * 0.5 - 16.0, 0.0, init_g.w + 32.0, init_g.h + 12.0),
            sticky_min_h: None,
            last_cursor: CursorKind::Default,
            needs_render: true,
            quit_requested: false,
            hover_open_due: None,
            leave_close_due: None,
            closed_at: None,
            tooltip_state: None,
            last_hovered_id: None,
            note_save_due: None,
            caret_blink_at: now,
            lp_drag_pending: None,
            active_slider: None,
            win_drag_start_cursor: None,
            win_drag_start_offset: 0.0,
            win_drag_last_offset: 0.0,
            win_drag_moved: false,
            triple_click: hit_test::ClickState::default(),
            tool_drag_orig: Vec::new(),
            tool_drag_row_h: 36.0,
            tool_drag_origin_y: 0.0,
            saved_foreground: None,
            has_kb_focus: false,
            cursor_inside: false,
            last_sys_poll: now - Duration::from_secs(10),
            last_privacy_poll: now - Duration::from_secs(10),
            last_fps_poll: now - Duration::from_secs(10),
            last_mixer_poll: now - Duration::from_secs(10),
            last_controls_poll: now - Duration::from_secs(10),
            volume_in_flight: false,
            last_weather_poll: now - Duration::from_secs(1000),
            last_trading_poll: now - Duration::from_secs(1000),
            last_usage_poll: now - Duration::from_secs(1000),
            last_minute: format::local_hm(),
            last_timer_sec: -1,
            last_eq_tick: now,
            last_lyric_check: now,
            last_vault_hello_check: false,
            weather_detect_started: false,
            shape_w: SpringVal::new(init_g.w),
            shape_h: SpringVal::new(init_g.h),
            shape_r: SpringVal::new(init_g.r),
            shape_ear: SpringVal::new(init_g.ear),
            shadow_op: TweenVal::new(0.0),
            open_op: TweenVal::new(0.0),
            pin_shake: ShakeAnim::default(),
            pin_shake_offset: 0.0,
            accent_tween: ColorTween::new([1.0, 1.0, 1.0]),
            accent_cache: AccentCache::default(),
            select_popup: None,
            context_menu: None,
            overview: OverviewUiState::default(),
            media: MediaUiState::default(),
            timer: TimerUiState::default(),
            todos: TodosUiState::default(),
            notes,
            clipboard: ClipboardUiState::default(),
            shelf: ShelfUiState::default(),
            ask: AskUiState::default(),
            convert: ConvertUiState::default(),
            trading: TradingUiState::default(),
            usage: UsageUiState::default(),
            weather: WeatherUiState::default(),
            system: SystemUiState::default(),
            vault: VaultUiState::default(),
            apps: AppsUiState::default(),
            launchpad: LaunchpadUiState::default(),
            settings_ui,
            snapshots: AppSnapshots::default(),
            showcase_mode: false,
            last_hit_sent: (0, 0, 0, 0),
            last_pinned_sent: None,
            last_passthrough_sent: None,
            last_eq_wanted: None,
        };
        app.update_shape_targets(true);
        app
    }

    /// Initial backend sync once window handle & background threads exist.
    pub fn startup_sync(&mut self) {
        self.sync_settings_side_effects();
        self.refresh_monitors();
        self.refresh_vault_status(false);
        self.check_vault_hello_supported();
        self.clipboard.items = clipboard::clipboard_list(&self.ctx.clipboard);
        self.media.np = media::media_get(&self.ctx.media);
        self.update_media_accent();
        self.apps.indexed = apps::list_apps(&self.ctx.apps);
        self.sync_added_apps_backend();
        self.snapshots.discord = discord::discord_state(&self.ctx.discord);
        self.poll_controls();
        if self.persisted.settings.weather.is_none()
            || self.persisted.settings.weather.as_ref().is_some_and(|w| w.auto)
        {
            self.detect_weather_ip(false);
        } else {
            self.fetch_weather_if_needed(true);
        }
        self.sync_timer_state();
        self.sync_hit_test();
    }

    pub fn save_persisted(&self) {
        if self.showcase_mode {
            return;
        }
        let _ = self.persisted.save(&self.ctx.app_data_dir);
    }

    pub fn flush_pending_saves(&mut self) {
        if self.note_save_due.take().is_some() {
            self.persisted.note = self.notes.buffer.text.clone();
            self.save_persisted();
        }
    }

    // ---------- Visibility / Layout Queries ----------

    pub fn visible_tabs(&self) -> Vec<&'static TabDef> {
        let mut out = Vec::new();
        for pref in &self.persisted.settings.tools {
            if pref.enabled {
                if let Some(t) = TABS.iter().find(|t| t.id == pref.id) {
                    out.push(t);
                }
            }
        }
        if out.is_empty() {
            out.push(&TABS[0]);
        }
        out
    }

    pub fn is_presenting(&self) -> bool {
        let p = &self.persisted.settings.presentation;
        p.manual || (p.auto && self.system.privacy.screen && !self.system.privacy_snoozed)
    }

    fn toggle_presentation(&mut self) {
        let rec = self.system.privacy.screen;
        let auto = self.persisted.settings.presentation.auto;
        if rec && auto && !self.persisted.settings.presentation.manual {
            self.system.privacy_snoozed = !self.system.privacy_snoozed;
        } else {
            self.persisted.settings.presentation.manual =
                !self.persisted.settings.presentation.manual;
            if self.persisted.settings.presentation.manual {
                self.system.privacy_snoozed = false;
            }
            self.save_persisted();
        }
        if self.is_presenting() {
            self.clipboard.preview_id = None;
            self.clipboard.preview = None;
        }
    }

    pub fn gaming_live(&self) -> bool {
        match self.persisted.settings.gaming.mode {
            GamingMode::Off => false,
            GamingMode::On => true,
            GamingMode::Fullscreen => self.system.fullscreen,
        }
    }

    pub fn live_activity_id(&self) -> Option<&'static str> {
        let s = &self.persisted.settings;
        if self.gaming_live() && self.system.stats.is_some() {
            return Some("system");
        }
        if s.tool_enabled("timer")
            && (self.persisted.timer.ends_at.is_some() || self.persisted.timer.finished)
        {
            return Some("timer");
        }
        if s.tool_enabled("discord") && self.snapshots.discord.call.is_some() {
            return Some("discord");
        }
        if s.tool_enabled("media") {
            let playing = self.media.np.as_ref().is_some_and(|n| n.is_playing);
            if playing && !s.clock_while_music {
                return Some("media");
            }
        }
        None
    }

    pub fn active_tab_size(&self) -> (f32, f32) {
        let def = find_tab(&self.active_tab);
        let mut w = def.w;
        let mut h = def.h;

        match self.active_tab.as_str() {
            "media" if self.media.mixer_open => {
                let rows = mixer_panel_rows(self.media.mixer_apps.len(), self.media.system_vol.is_some());
                if rows > 0 {
                    h = 212.0 + rows as f32 * crate::views::now_playing::MIXER_ROW + 14.0;
                }
            }
            "clipboard" if self.clipboard.preview_id.is_some() => {
                let ph = self.clipboard.preview_h.max(120.0);
                h = (crate::views::clipboard::ROW_H + 8.0 + ph + 86.0).min(520.0);
                w = w.max(600.0);
            }
            "apps" => {
                let (sections, all) = self.apps_sections();
                let mut rows_h = 0.0;
                if all.is_empty() {
                    rows_h = 64.0;
                } else {
                    for (t, rows) in &sections {
                        if t.is_some() {
                            rows_h += crate::views::apps::HEADER_HEIGHT;
                        }
                        rows_h += rows.len() as f32 * crate::views::apps::ITEM_HEIGHT;
                    }
                }
                let notice_h = if self.apps.notice.as_ref().is_some_and(|(_, u)| *u > Instant::now()) {
                    28.0
                } else {
                    0.0
                };
                // header(36) + pad(8) + search(34) + gap(6) + notice + rows + dock(48)
                h = (36.0 + 8.0 + 34.0 + 6.0 + notice_h + rows_h + 48.0).clamp(180.0, 520.0);
            }
            "launchpad" if self.launchpad.form_open => {
                h = 330.0;
            }
            "settings" => {
                w = 600.0;
                h = 440.0;
            }
            _ => {}
        }
        (w, h)
    }

    pub fn target_geometry(&self) -> NotchGeometry {
        let focus = self.persisted.focus_mode;
        let line = focus && self.persisted.settings.display.focus_style == FocusStyle::Line;
        let live_id = self.live_activity_id();
        let slim_fs = self.persisted.settings.display.visibility == VisibilityMode::SlimFullscreen
            && self.system.fullscreen
            && live_id != Some("system");
        let idle_line = !focus
            && (if slim_fs {
                IdleStyle::Line
            } else {
                self.persisted.settings.display.idle_style
            }) == IdleStyle::Line;
        let alert = idle_line && self.persisted.timer.finished;

        if self.status == NotchStatus::Open {
            let (w, h) = self.active_tab_size();
            return open_geometry(w, h);
        }
        if line {
            return GEOM_LINE;
        }
        if idle_line && !alert {
            return if self.status == NotchStatus::Peek {
                GEOM_LINE_PEEK
            } else {
                GEOM_LINE
            };
        }
        if let Some(lid) = live_id {
            if lid == "system" {
                return GEOM_GAMING;
            }
            return GEOM_LIVE;
        }
        if self.status == NotchStatus::Peek {
            GEOM_PEEK
        } else {
            GEOM_CLOSED
        }
    }

    pub fn update_shape_targets(&mut self, snap: bool) {
        let g = self.target_geometry();
        let is_open = self.status == NotchStatus::Open;
        let spec = if is_open {
            if self.shape_h.target > 100.0 {
                SPRING_MORPH
            } else {
                SPRING_OPEN
            }
        } else if self.status == NotchStatus::Peek {
            SPRING_PEEK
        } else {
            SPRING_CLOSE
        };

        if snap {
            self.shape_w.snap(g.w);
            self.shape_h.snap(g.h);
            self.shape_r.snap(g.r);
            self.shape_ear.snap(g.ear);
            self.shadow_op.snap(if is_open { 1.0 } else { 0.0 });
            self.open_op.snap(if is_open { 1.0 } else { 0.0 });
        } else {
            self.shape_w.set_target(g.w, spec);
            self.shape_h.set_target(g.h, spec);
            self.shape_r.set_target(g.r, spec);
            self.shape_ear.set_target(g.ear, spec);
            self.shadow_op.animate_to(if is_open { 1.0 } else { 0.0 }, FADE_DUR, 0.0);
            if is_open {
                self.open_op
                    .animate_to(1.0, CONTENT_ENTER_DUR, CONTENT_ENTER_DELAY);
            } else {
                self.open_op.animate_to(0.0, CONTENT_EXIT_DUR, 0.0);
            }
        }
        self.needs_render = true;
    }

    // ---------- Notch Open/Close State Machine ----------

    fn has_interaction_hold(&self) -> bool {
        self.drag_hovering
            || self.select_popup.is_some()
            || self.context_menu.is_some()
            || self.dragging_window
            || self.active_slider.is_some()
            || self.lp_drag_pending.is_some()
            || self.settings_ui.tool_drag_id.is_some()
            || self.apps.picking
            || self.launchpad.f_picking
            || self.vault.hello_waiting
    }

    fn may_auto_close(&self) -> bool {
        let editing = self.has_kb_focus && self.ui.focused_input.is_some();
        !self.pinned && !self.has_interaction_hold() && !editing
    }

    fn schedule_leave_if_needed(&mut self) {
        if !self.cursor_inside
            && !self.has_kb_focus
            && self.status == NotchStatus::Open
            && self.may_auto_close()
        {
            self.leave_close_due = Some(Instant::now() + LEAVE_GRACE);
        }
    }

    pub fn open_notch(&mut self, tab: Option<&str>, by_drag: bool, take_focus: bool) {
        if self.persisted.focus_mode && tab.is_none() && !by_drag {
            return;
        }
        let was_open = self.status == NotchStatus::Open;
        if let Some(t) = tab {
            self.set_tab(t);
        } else if !was_open {
            let resume = self
                .closed_at
                .is_some_and(|at| at.elapsed() <= RESUME_WINDOW);
            if !resume {
                if let Some(first) = self.visible_tabs().first() {
                    let target = self
                        .live_activity_id()
                        .filter(|lid| self.persisted.settings.tool_enabled(lid))
                        .unwrap_or(first.id);
                    self.set_tab(target);
                }
            }
        }
        self.status = NotchStatus::Open;
        self.hover_open_due = None;
        self.leave_close_due = None;
        self.opened_by_drag = by_drag;
        self.update_shape_targets(false);
        self.on_tab_entered(take_focus);
        if take_focus {
            self.set_keyboard_focus(true);
            if self.active_tab == "apps" {
                self.focus_input(Some("apps:q".into()));
            }
        }
        self.sync_hit_test();
    }

    pub fn close_notch(&mut self, force: bool) {
        if !force && (self.pinned || self.has_interaction_hold()) {
            return;
        }
        if force {
            self.pinned = false;
            self.select_popup = None;
            self.context_menu = None;
        }
        if self.status != NotchStatus::Closed {
            if self.status == NotchStatus::Open {
                self.closed_at = Some(Instant::now());
            }
            self.status = NotchStatus::Closed;
            self.sticky_min_h = None;
            self.tooltip_state = None;
            self.last_hovered_id = None;
            self.ui.hovered_id = None;
            self.opened_by_drag = false;
            self.hover_open_due = None;
            self.leave_close_due = None;
            self.focus_input(None);
            self.set_keyboard_focus(false);
            self.update_shape_targets(false);
            self.sync_hit_test();
        }
    }

    pub fn set_tab(&mut self, tab: &str) {
        if self.active_tab == tab {
            return;
        }
        let (_, old_h) = self.active_tab_size();
        self.prev_tab = self.active_tab.clone();
        self.active_tab = tab.to_string();
        let (_, new_h) = self.active_tab_size();
        self.select_popup = None;
        self.context_menu = None;
        self.tooltip_state = None;
        self.last_hovered_id = None;
        self.ui.hovered_id = None;
        if self.status == NotchStatus::Open && new_h < old_h {
            // Keep the bottom hit edge sticky when shrinking tabs (matching main useStickyHeight).
            let floor_h = old_h + hit_test::HIT_PAD_BOTTOM;
            self.sticky_min_h = Some(self.sticky_min_h.unwrap_or(0.0).max(floor_h));
        } else if self.status != NotchStatus::Open {
            self.sticky_min_h = None;
        }
        self.focus_input(None);
        if self.status == NotchStatus::Open {
            self.on_tab_entered(self.has_kb_focus);
            self.update_shape_targets(false);
        }
        self.refresh_hit_rect();
        self.sync_hit_test();
        self.needs_render = true;
    }

    fn on_tab_entered(&mut self, take_focus: bool) {
        match self.active_tab.as_str() {
            "overview" => {
                self.poll_controls();
                self.fetch_weather_if_needed(false);
            }
            "media" => {
                self.poll_controls();
                if self.media.mixer_open {
                    self.poll_mixer();
                }
                self.maybe_fetch_lyrics();
            }
            "clipboard" => {
                self.clipboard.items = clipboard::clipboard_list(&self.ctx.clipboard);
            }
            "shelf" => {
                self.ensure_shelf_previews();
            }
            "weather" => {
                self.fetch_weather_if_needed(false);
            }
            "trading" => {
                self.fetch_trading(false);
            }
            "usage" => {
                self.fetch_usage(false);
            }
            "system" => {
                self.poll_system(true);
            }
            "vault" => {
                self.refresh_vault_status(true);
            }
            "apps" => {
                let bad = apps::check_added_apps(&self.ctx.apps);
                self.apps.unavailable_ids = bad.into_iter().collect();
                self.refresh_apps_list();
                if take_focus {
                    self.focus_input(Some("apps:q".into()));
                }
            }
            "settings" => {
                self.settings_ui.autostart = autostart::is_enabled();
                self.refresh_monitors();
                for &sec in KNOWN_SECRETS {
                    self.settings_ui
                        .secret_has
                        .insert(sec.to_string(), secrets::secret_has(sec.to_string()));
                }
            }
            _ => {}
        }
        self.sync_audio_loopback();
    }

    pub fn focus_input(&mut self, id: Option<String>) {
        if self.ui.focused_input != id {
            let had_input = self.ui.focused_input.is_some();
            self.ui.focused_input = id.clone();
            self.ui.caret_blink_on = true;
            self.caret_blink_at = Instant::now();
            if id.is_some() && self.status == NotchStatus::Open {
                self.set_keyboard_focus(true);
            } else if had_input && id.is_none() {
                // Keep window keyboard focus until the notch closes (matching main);
                // only schedule a leave close if the cursor is outside and focus is gone.
                self.schedule_leave_if_needed();
            }
            self.needs_render = true;
        }
    }

    fn set_noactivate_style(hwnd: HWND, noactivate: bool) {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
            };
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let bit = WS_EX_NOACTIVATE.0 as isize;
            let want = if noactivate { ex | bit } else { ex & !bit };
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
        }
    }

    pub fn set_keyboard_focus(&mut self, want: bool) {
        let Some(hwnd) = self.ctx.hwnd() else { return };
        unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
            use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
            if want {
                if self.has_kb_focus && GetForegroundWindow() == hwnd {
                    return;
                }
                let prev = GetForegroundWindow();
                if prev != hwnd && !prev.is_invalid() {
                    self.saved_foreground = Some(prev);
                }
                Self::set_noactivate_style(hwnd, false);
                let fg_ok = SetForegroundWindow(hwnd).as_bool() || GetForegroundWindow() == hwnd;
                let _ = SetFocus(Some(hwnd));
                self.has_kb_focus = fg_ok;
            } else {
                self.has_kb_focus = false;
                Self::set_noactivate_style(hwnd, true);
                if let Some(prev) = self.saved_foreground.take() {
                    if !prev.is_invalid()
                        && windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(prev)).as_bool()
                        && GetForegroundWindow() == hwnd
                    {
                        let _ = SetForegroundWindow(prev);
                    }
                }
            }
        }
    }

    // ---------- Settings Side Effects ----------

    pub fn sync_settings_side_effects(&mut self) {
        let s = &self.persisted.settings;
        display::display_apply(
            display::Config {
                hide_fullscreen: s.display.visibility == VisibilityMode::HideFullscreen,
                monitor: s.display.monitor.clone(),
                offset: s.display.offset,
                gaming: s.gaming.mode != GamingMode::Off,
            },
            &self.ctx,
        );
        let clip_mode = if s.tool_enabled("clipboard") {
            "all"
        } else if s.tool_enabled("ask") {
            "text"
        } else {
            "off"
        };
        clipboard::clipboard_mode(clip_mode, &self.ctx);
        discord::discord_configure(
            s.tool_enabled("discord"),
            s.discord.client_id.clone(),
            self.ctx.clone(),
        );
        self.sync_audio_loopback();
        self.sync_hit_test();
    }

    fn sync_audio_loopback(&mut self) {
        let live_media = self.status != NotchStatus::Open && self.live_activity_id() == Some("media");
        let open_eq = self.status == NotchStatus::Open
            && matches!(self.active_tab.as_str(), "media" | "overview");
        let playing = self.media.np.as_ref().is_some_and(|n| n.is_playing);
        let want = playing && (live_media || open_eq) && !self.persisted.focus_mode;
        if self.last_eq_wanted != Some(want) {
            self.last_eq_wanted = Some(want);
            audio::audio_levels(want, &self.ctx.audio);
            self.media.eq_enabled = want;
        }
    }

    pub fn refresh_hit_rect(&mut self) {
        let focus = self.persisted.focus_mode;
        let line = focus && self.persisted.settings.display.focus_style == FocusStyle::Line;
        let live_id = self.live_activity_id();
        let slim_fs = self.persisted.settings.display.visibility == VisibilityMode::SlimFullscreen
            && self.system.fullscreen
            && live_id != Some("system");
        let idle_line = !focus
            && (if slim_fs { IdleStyle::Line } else { self.persisted.settings.display.idle_style })
                == IdleStyle::Line;
        let alert = idle_line && self.persisted.timer.finished;
        let line_idle = idle_line && !alert;
        let tight_hit = line || (line_idle && self.status != NotchStatus::Open);
        let hr = hit_test::compute_hit_rect(
            crate::gfx::device::LOGICAL_W,
            self.shape_w.value,
            self.shape_h.value,
            tight_hit,
            self.sticky_min_h,
        );
        self.current_hit_rect = Rect::new(hr.x as f32, hr.y as f32, hr.w as f32, hr.h as f32);
    }

    pub fn sync_hit_test(&mut self) {
        let r = self.current_hit_rect;
        let tup = (
            (r.x * 10.0).round() as i32,
            (r.y * 10.0).round() as i32,
            (r.w * 10.0).round() as i32,
            (r.h * 10.0).round() as i32,
        );
        if tup != self.last_hit_sent {
            self.last_hit_sent = tup;
            self.ctx.hit_test.set_hit_rect(hit_test::HitRect {
                x: r.x as f64,
                y: r.y as f64,
                w: r.w as f64,
                h: r.h as f64,
            });
            let focus = self.persisted.focus_mode;
            let line = focus && self.persisted.settings.display.focus_style == FocusStyle::Line;
            let focus_rect = if line {
                hit_test::HitRect {
                    x: r.x as f64,
                    y: r.y as f64,
                    w: r.w as f64,
                    h: r.h as f64,
                }
            } else {
                let bw = self.shape_w.value.max(0.0) as f64;
                let bh = self.shape_h.value.max(0.0) as f64;
                hit_test::HitRect {
                    x: (crate::gfx::device::LOGICAL_W as f64 - bw) * 0.5,
                    y: 0.0,
                    w: bw,
                    h: bh,
                }
            };
            self.ctx.hit_test.set_focus_rect(focus_rect);
        }
        let pin_hold = self.pinned || self.dragging_window || self.active_slider.is_some();
        if self.last_pinned_sent != Some(pin_hold) {
            self.last_pinned_sent = Some(pin_hold);
            self.ctx.hit_test.set_pinned(pin_hold);
        }
        let pass = self.persisted.focus_mode;
        if self.last_passthrough_sent != Some(pass) {
            self.last_passthrough_sent = Some(pass);
            self.ctx.hit_test.set_passthrough(pass);
        }
    }

    // ---------- Events from Background Threads ----------

    pub fn on_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::UiTask(f) => f(self),
            AppEvent::AiDelta { id, text } => {
                if self.ask.streaming_id.as_deref() == Some(id.as_str()) {
                    if let Some(last) = self.ask.messages.last_mut() {
                        if !last.is_user {
                            last.content.push_str(&text);
                        }
                    }
                    self.ask.scroll_y = f32::MAX;
                    self.needs_render = true;
                }
            }
            AppEvent::AudioLevels(levels) => {
                self.media.eq_levels = levels;
                self.needs_render = true;
            }
            AppEvent::ClipboardUpdate(items) => {
                self.clipboard.items = items;
                self.needs_render = true;
            }
            AppEvent::DiscordState(snap) => {
                self.snapshots.discord = snap;
                self.update_shape_targets(false);
                self.needs_render = true;
            }
            AppEvent::Fullscreen(fs) => {
                if self.system.fullscreen != fs {
                    self.system.fullscreen = fs;
                    self.update_shape_targets(false);
                    if fs && self.gaming_live() {
                        self.poll_system(true);
                    }
                    self.needs_render = true;
                }
            }
            AppEvent::DragHover(over) => {
                self.drag_hovering = over;
                if over {
                    let target = if self.persisted.settings.tool_enabled(&self.file_tool) {
                        self.file_tool.clone()
                    } else if self.persisted.settings.tool_enabled("convert") {
                        "convert".into()
                    } else if self.persisted.settings.tool_enabled("shelf") {
                        "shelf".into()
                    } else {
                        self.active_tab.clone()
                    };
                    self.open_notch(Some(&target), true, false);
                } else if self.opened_by_drag && !self.pinned && !self.cursor_inside {
                    self.leave_close_due = Some(Instant::now() + LEAVE_GRACE);
                }
                self.needs_render = true;
            }
            AppEvent::Drop(paths) => {
                self.drag_hovering = false;
                if !paths.is_empty() {
                    let target = if self.active_tab == "shelf" || self.active_tab == "convert" {
                        self.active_tab.clone()
                    } else if self.persisted.settings.tool_enabled(&self.file_tool) {
                        self.file_tool.clone()
                    } else {
                        "convert".into()
                    };
                    self.open_notch(Some(&target), true, false);
                    self.ingest_paths(paths);
                }
                self.needs_render = true;
            }
            AppEvent::FocusExit => {
                self.triple_click = hit_test::ClickState::default();
                if self.persisted.focus_mode {
                    self.persisted.focus_mode = false;
                    self.save_persisted();
                    self.sync_hit_test();
                    self.update_shape_targets(false);
                    self.needs_render = true;
                }
            }
            AppEvent::FocusSet(on) => {
                self.triple_click = hit_test::ClickState::default();
                self.persisted.focus_mode = on;
                self.save_persisted();
                if on {
                    self.close_notch(true);
                }
                self.sync_audio_loopback();
                self.sync_hit_test();
                self.update_shape_targets(false);
                self.needs_render = true;
            }
            AppEvent::Hover(inside) => {
                if !inside {
                    self.tooltip_state = None;
                    self.last_hovered_id = None;
                    self.ui.hovered_id = None;
                }
                if self.persisted.focus_mode {
                    return;
                }
                self.cursor_inside = inside;
                if crate::perf::enabled() {
                    let r = self.current_hit_rect;
                    crate::perf::log(&format!(
                        "HOVER inside={inside} status={:?} kb={} pin={} slider={} rect=({:.1},{:.1},{:.1},{:.1})",
                        self.status, self.has_kb_focus, self.pinned, self.active_slider.is_some(), r.x, r.y, r.w, r.h
                    ));
                }
                if inside {
                    self.leave_close_due = None;
                    if self.status == NotchStatus::Closed {
                        self.status = NotchStatus::Peek;
                        self.update_shape_targets(false);
                        if self.persisted.settings.open_mode == OpenMode::Hover {
                            let delay = self.persisted.settings.hover_delay.ms();
                            self.hover_open_due = Some(Instant::now() + Duration::from_millis(delay));
                        }
                    }
                } else {
                    self.hover_open_due = None;
                    self.tooltip_state = None;
                    self.ui.hovered_id = None;
                    if self.status == NotchStatus::Peek {
                        self.status = NotchStatus::Closed;
                        self.update_shape_targets(false);
                    } else if self.status == NotchStatus::Open && self.may_auto_close() {
                        self.leave_close_due = Some(Instant::now() + LEAVE_GRACE);
                    }
                }
                self.needs_render = true;
            }
            AppEvent::MediaUpdate(np) => {
                let prev_art = self.media.np.as_ref().and_then(|n| n.artwork.clone());
                let prev_key = self
                    .media
                    .np
                    .as_ref()
                    .map(|n| format!("{}—{}", n.title, n.artist));
                let next_key = np.as_ref().map(|n| format!("{}—{}", n.title, n.artist));
                if prev_key != next_key {
                    self.media.title_marquee_offset = 0.0;
                    self.media.marquee_offset = 0.0;
                    if np.as_ref().is_some_and(|n| n.artwork.is_none()) && prev_art.is_some() {
                        self.media.held_artwork = prev_art;
                        self.media.art_hold_until = Some(Instant::now() + Duration::from_millis(1200));
                    }
                }
                // Respect brief seek guard so UI doesn't bounce back while OS updates position
                if let (Some(guard), Some(cur), Some(mut incoming)) =
                    (self.media.seek_guard_until, self.media.np.as_ref(), np.clone())
                {
                    if guard > Instant::now() && cur.title == incoming.title && cur.artist == incoming.artist {
                        incoming.position = self.media.live_position();
                        self.media.np = Some(incoming);
                    } else {
                        self.media.np = np;
                    }
                } else {
                    self.media.np = np;
                }
                self.media.received_at = Instant::now();
                if self.media.np.as_ref().is_some_and(|n| n.artwork.is_some()) {
                    self.media.held_artwork = None;
                    self.media.art_hold_until = None;
                }
                self.update_media_accent();
                self.sync_audio_loopback();
                self.update_shape_targets(false);
                if self.status == NotchStatus::Open && self.active_tab == "media" {
                    self.maybe_fetch_lyrics();
                }
                self.needs_render = true;
            }
            AppEvent::Open(tab) => {
                if self.persisted.focus_mode {
                    self.persisted.focus_mode = false;
                    self.save_persisted();
                }
                self.open_notch(tab.as_deref(), false, true);
            }
            AppEvent::Shortcut => {
                if self.status == NotchStatus::Open {
                    self.close_notch(true);
                } else {
                    if self.persisted.focus_mode {
                        self.persisted.focus_mode = false;
                        self.save_persisted();
                    }
                    self.open_notch(None, false, true);
                }
            }
            AppEvent::TrayAutostart(on) => {
                self.settings_ui.autostart = on;
                self.needs_render = true;
            }
            AppEvent::TrayQuit => {
                self.flush_pending_saves();
                self.quit_requested = true;
            }
        }
    }

    pub fn on_deactivate(&mut self) {
        self.has_kb_focus = false;
        self.saved_foreground = None;
        if let Some(hwnd) = self.ctx.hwnd() {
            Self::set_noactivate_style(hwnd, true);
        }
        if !self.pinned && !self.has_interaction_hold() {
            self.ui.focused_input = None;
            if self.status == NotchStatus::Open {
                self.close_notch(false);
            }
        }
    }

    // ---------- Actions ----------

    pub fn handle_action(&mut self, action: Action) {
        self.needs_render = true;
        match action {
            Action::NotchClick => {
                if self.status != NotchStatus::Open {
                    self.open_notch(None, false, true);
                }
            }
            Action::TogglePin => {
                self.pinned = !self.pinned;
                self.sync_hit_test();
                if !self.pinned {
                    self.schedule_leave_if_needed();
                }
            }
            Action::EnterFocusMode => {
                self.triple_click = hit_test::ClickState::default();
                self.tooltip_state = None;
                self.last_hovered_id = None;
                self.ui.hovered_id = None;
                self.persisted.focus_mode = true;
                self.save_persisted();
                self.close_notch(true);
                self.sync_audio_loopback();
            }
            Action::NavigateTab(id) => {
                self.set_tab(&id);
            }
            Action::ToggleSettings => {
                if self.active_tab == "settings" {
                    let back = if self.prev_tab == "settings" {
                        self.visible_tabs()[0].id.to_string()
                    } else {
                        self.prev_tab.clone()
                    };
                    self.set_tab(&back);
                } else {
                    self.set_tab("settings");
                }
            }
            Action::OpenSettingsSection(sec) => {
                self.settings_ui.page = match sec.as_str() {
                    "ask" | "usage" => "ai".into(),
                    "discord" | "trading" => "accounts".into(),
                    "weather" | "vault" | "alarm" => "options".into(),
                    other => other.into(),
                };
                self.settings_ui.scroll_y = 0.0;
                self.set_tab("settings");
            }
            Action::DismissNotice => {
                self.apps.notice = None;
                self.launchpad.notice = None;
                self.vault.notice = None;
                self.update_shape_targets(false);
            }
            Action::TogglePresentation => {
                self.toggle_presentation();
            }
            Action::ToggleFocusDnd => {
                let target = !self.overview.focus.as_ref().is_some_and(|f| f.active);
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    if let Ok(f) = controls::focus_set(target).await {
                        ctx.dispatch(move |app| {
                            app.overview.focus = Some(f);
                            app.needs_render = true;
                        });
                    }
                });
            }
            Action::ToggleMasterMute => {
                let next = !self
                    .overview
                    .volume
                    .as_ref()
                    .or(self.media.system_vol.as_ref())
                    .is_some_and(|v| v.muted);
                controls::request_volume_set(&self.ctx, None, Some(next));
            }
            Action::SetMasterVolume(v) => {
                let lvl = clamp_unit_level(v);
                controls::request_volume_set(&self.ctx, Some(lvl), None);
            }
            // Media
            Action::MediaOpenSource => {
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let _ = mixer::media_open_source(ctx.clone()).await;
                });
            }
            Action::MediaPrev => self.media_cmd("previous", None),
            Action::MediaToggle => self.media_cmd("toggle", None),
            Action::MediaNext => self.media_cmd("next", None),
            Action::MediaToggleMixer => {
                let _sec = crate::perf::enter_section(crate::perf::SEC_MIXER_TOGGLE);
                self.media.mixer_open = !self.media.mixer_open;
                crate::perf::log_tid(&format!("APP MediaToggleMixer open={}", self.media.mixer_open));
                if self.media.mixer_open {
                    self.media.mixer_timed_out = false;
                    self.media.mixer_loading = self.media.mixer_apps.is_empty();
                    self.last_mixer_poll = Instant::now();
                    self.poll_mixer();
                } else {
                    self.media.mixer_req_gen = self.media.mixer_req_gen.wrapping_add(1);
                    self.media.mixer_loading = false;
                    self.media.mixer_timed_out = false;
                }
                self.update_shape_targets(false);
            }
            Action::MixerToggleMute(id) => {
                if id == "system" {
                    self.handle_action(Action::ToggleMasterMute);
                } else if let Some(a) = self.media.mixer_apps.iter_mut().find(|a| a.id == id) {
                    let next = !a.muted;
                    a.muted = next;
                    mixer::request_set(&self.ctx, id, None, Some(next));
                }
            }
            Action::MixerSetLevel(id, v) => {
                let lvl = clamp_unit_level(v);
                if id == "system" {
                    if let Some(vol) = self.overview.volume.as_mut() {
                        vol.level = lvl;
                        if lvl > 0.0 {
                            vol.muted = false;
                        }
                    }
                    if let Some(vol) = self.media.system_vol.as_mut() {
                        vol.level = lvl;
                        if lvl > 0.0 {
                            vol.muted = false;
                        }
                    }
                    self.handle_action(Action::SetMasterVolume(lvl));
                } else {
                    if let Some(a) = self.media.mixer_apps.iter_mut().find(|a| a.id == id) {
                        a.level = lvl;
                        if lvl > 0.0 {
                            a.muted = false;
                        }
                    }
                    mixer::request_set(&self.ctx, id, Some(lvl), None);
                }
            }
            Action::MediaSeek(secs) => {
                let target_pos = if let Some(np) = self.media.np.as_mut() {
                    let clamped = secs.max(0.0) as f64;
                    np.position = if np.duration > 0.0 {
                        clamped.min(np.duration)
                    } else {
                        clamped
                    };
                    Some(np.position)
                } else {
                    None
                };
                if let Some(pos) = target_pos {
                    self.media.received_at = Instant::now();
                    self.media.seek_guard_until = Some(Instant::now() + Duration::from_millis(900));
                    self.media_cmd("seek", Some(pos));
                }
            }
            // Timer
            Action::TimerMode(mode) => {
                audio_alarm::stop_alarm();
                self.timer.ringing = false;
                let default_dur = match mode {
                    TimerMode::Focus => 1500,
                    TimerMode::Break => 300,
                };
                self.persisted.timer.mode = mode;
                self.persisted.timer.duration = default_dur;
                self.persisted.timer.remaining = default_dur as f64;
                self.persisted.timer.ends_at = None;
                self.persisted.timer.finished = false;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::TimerPreset(secs) => {
                audio_alarm::stop_alarm();
                self.timer.ringing = false;
                self.timer.editing_custom = false;
                self.persisted.timer.duration = secs;
                self.persisted.timer.remaining = secs as f64;
                self.persisted.timer.ends_at = None;
                self.persisted.timer.finished = false;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::TimerEditCustom => {
                let mins = self
                    .persisted
                    .timer
                    .custom_for(self.persisted.timer.mode)
                    .map(|s| (s / 60).max(1))
                    .unwrap_or(self.persisted.timer.duration / 60);
                self.timer.custom_input.set(&mins.to_string());
                self.timer.custom_input.select_all();
                self.timer.editing_custom = true;
                self.focus_input(Some("timer:custom".into()));
            }
            Action::TimerSubmitCustom => {
                if let Ok(mins) = self.timer.custom_input.text.trim().parse::<u64>() {
                    let m = mins.clamp(1, 180);
                    let secs = m * 60;
                    let mode = self.persisted.timer.mode;
                    self.persisted.timer.set_custom(mode, Some(secs));
                    self.persisted.timer.duration = secs;
                    self.persisted.timer.remaining = secs as f64;
                    self.persisted.timer.ends_at = None;
                    self.persisted.timer.finished = false;
                    self.save_persisted();
                }
                self.timer.editing_custom = false;
                self.focus_input(None);
            }
            Action::TimerCancelCustom => {
                self.timer.editing_custom = false;
                self.focus_input(None);
            }
            Action::TimerStartPause => {
                if self.persisted.timer.finished {
                    self.handle_action(Action::TimerDismiss);
                    return;
                }
                if let Some(ends) = self.persisted.timer.ends_at.take() {
                    let now = now_ms();
                    self.persisted.timer.remaining = if ends <= now {
                        0.0
                    } else {
                        (ends - now) as f64 / 1000.0
                    };
                } else {
                    let rem = if self.persisted.timer.remaining <= 0.5 {
                        self.persisted.timer.duration as f64
                    } else {
                        self.persisted.timer.remaining
                    };
                    self.persisted.timer.ends_at = Some(now_ms() + (rem * 1000.0).round() as u64);
                    self.persisted.timer.finished = false;
                }
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::TimerReset => {
                audio_alarm::stop_alarm();
                self.timer.ringing = false;
                self.persisted.timer.ends_at = None;
                self.persisted.timer.remaining = self.persisted.timer.duration as f64;
                self.persisted.timer.finished = false;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::TimerSilence => {
                audio_alarm::stop_alarm();
                self.timer.ringing = false;
            }
            Action::TimerDismiss => {
                audio_alarm::stop_alarm();
                self.timer.ringing = false;
                self.persisted.timer.ends_at = None;
                self.persisted.timer.remaining = self.persisted.timer.duration as f64;
                self.persisted.timer.finished = false;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            // Todos
            Action::TodoAdd => {
                let text = self.todos.draft.text.trim().to_string();
                if !text.is_empty() {
                    self.persisted.todos.insert(
                        0,
                        TodoItem {
                            id: new_uuid(),
                            text,
                            done: false,
                            starred: false,
                        },
                    );
                    self.todos.draft.clear();
                    self.save_persisted();
                }
            }
            Action::TodoToggle(id) => {
                if let Some(t) = self.persisted.todos.iter_mut().find(|t| t.id == id) {
                    t.done = !t.done;
                    self.save_persisted();
                }
            }
            Action::TodoStar(id) => {
                if let Some(t) = self.persisted.todos.iter_mut().find(|t| t.id == id) {
                    t.starred = !t.starred;
                    self.save_persisted();
                }
            }
            Action::TodoDelete(id) => {
                self.persisted.todos.retain(|t| t.id != id);
                self.save_persisted();
            }
            // Clipboard
            Action::ClipFilter(f) => {
                self.clipboard.filter = f;
                self.clipboard.scroll_x = 0.0;
            }
            Action::ClipClear => {
                clipboard::clipboard_clear(&self.ctx);
                self.clipboard.items.clear();
                self.clipboard.preview_id = None;
                self.clipboard.preview = None;
                self.update_shape_targets(false);
            }
            Action::ClipCardClick(id) => {
                if self.clipboard.preview_id == Some(id) {
                    self.clipboard.preview_id = None;
                    self.clipboard.preview = None;
                    self.update_shape_targets(false);
                } else {
                    self.clipboard.preview_id = Some(id);
                    self.clipboard.preview = None;
                    self.clipboard.preview_h = 180.0;
                    self.update_shape_targets(false);
                    let ctx = self.ctx.clone();
                    self.ctx.spawn_async(async move {
                        if let Ok(prev) = clipboard::clipboard_preview(id, ctx.clone()).await {
                            ctx.dispatch(move |app| {
                                if app.clipboard.preview_id == Some(id) {
                                    if let Some(p) = &prev {
                                        if p.width > 0 && p.height > 0 {
                                            let max_w: f32 = 560.0;
                                            let ratio = p.height as f32 / p.width as f32;
                                            app.clipboard.preview_w = (max_w.min(crate::views::clipboard::PREVIEW_MAX_H / ratio.max(0.01))).max(40.0);
                                            app.clipboard.preview_h = (max_w * ratio)
                                                .clamp(120.0, crate::views::clipboard::PREVIEW_MAX_H);
                                        } else {
                                            app.clipboard.preview_w = 240.0;
                                            app.clipboard.preview_h = 200.0;
                                        }
                                    }
                                    app.clipboard.preview = prev;
                                    app.update_shape_targets(false);
                                    app.needs_render = true;
                                }
                            });
                        }
                    });
                }
            }
            Action::ClipCopy(id) => {
                if clipboard::clipboard_copy(id, &self.ctx).is_ok() {
                    self.clipboard.copied_id = Some((id, Instant::now() + Duration::from_millis(1200)));
                }
            }
            Action::ClipRemove(id) => {
                clipboard::clipboard_delete(id, &self.ctx);
                self.clipboard.items.retain(|i| i.id != id);
                if self.clipboard.preview_id == Some(id) {
                    self.clipboard.preview_id = None;
                    self.clipboard.preview = None;
                    self.update_shape_targets(false);
                }
            }
            Action::ClipClosePreview => {
                self.clipboard.preview_id = None;
                self.clipboard.preview = None;
                self.update_shape_targets(false);
            }
            // Shelf
            Action::ShelfPasteHint => self.paste_files_into_active_tool(),
            Action::ShelfCopyAll => {
                let paths: Vec<String> = self.persisted.shelf.iter().map(|s| s.path.clone()).collect();
                if !paths.is_empty() && convert::copy_files(paths).is_ok() {
                    self.shelf.copied_key = Some(("all".into(), Instant::now() + Duration::from_millis(1200)));
                }
            }
            Action::ShelfClear => {
                self.persisted.shelf.clear();
                self.save_persisted();
            }
            Action::ShelfOpen(p) => {
                let _ = convert::open_path(p);
            }
            Action::ShelfReveal(p) => {
                let _ = convert::reveal_file(p);
            }
            Action::ShelfCopy(p) => {
                if convert::copy_files(vec![p.clone()]).is_ok() {
                    self.shelf.copied_key = Some((p, Instant::now() + Duration::from_millis(1200)));
                }
            }
            Action::ShelfRemove(p) => {
                self.persisted.shelf.retain(|s| s.path != p);
                self.save_persisted();
            }
            // Ask
            Action::AskClear => {
                if let Some(id) = self.ask.streaming_id.take() {
                    ai::ai_cancel(id, &self.ctx);
                }
                self.ask.messages.clear();
                self.ask.error = None;
                self.ask.scroll_y = 0.0;
            }
            Action::AskQuickAction(i) => {
                if let Some((_, _, prefix)) = crate::views::ask::QUICK_ACTIONS.get(i) {
                    let clip_txt = arboard::Clipboard::new()
                        .and_then(|mut c| c.get_text())
                        .unwrap_or_default();
                    let prompt = if clip_txt.trim().is_empty() {
                        prefix.to_string()
                    } else {
                        format!("{prefix}{}", clip_txt.trim())
                    };
                    self.ask.draft.set(&prompt);
                    self.focus_input(Some("ask:draft".into()));
                }
            }
            Action::AskSendOrStop => {
                if let Some(id) = self.ask.streaming_id.take() {
                    ai::ai_cancel(id, &self.ctx);
                    return;
                }
                let text = self.ask.draft.text.trim().to_string();
                if text.is_empty() {
                    return;
                }
                self.ask.draft.clear();
                self.ask.error = None;
                self.ask.messages.push(ChatMessage { is_user: true, content: text });
                self.ask.messages.push(ChatMessage { is_user: false, content: String::new() });
                let req_id = new_uuid();
                self.ask.streaming_id = Some(req_id.clone());
                self.ask.scroll_y = f32::MAX;

                let prov = self.persisted.settings.ask.provider;
                let pcfg = self.persisted.settings.ask.config(prov);
                let msgs: Vec<ai::Msg> = self
                    .ask
                    .messages
                    .iter()
                    .filter(|m| !m.content.is_empty())
                    .map(|m| ai::Msg {
                        role: if m.is_user { "user".into() } else { "assistant".into() },
                        content: m.content.clone(),
                    })
                    .collect();
                let chat_cfg = ai::ChatConfig {
                    provider: prov.id().to_string(),
                    model: pcfg.model,
                    effort: Some(pcfg.effort.id().to_string()),
                    base_url: if pcfg.base_url.trim().is_empty() {
                        None
                    } else {
                        Some(pcfg.base_url)
                    },
                };
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = ai::ai_chat(req_id.clone(), chat_cfg, msgs, ctx.clone()).await;
                    ctx.dispatch(move |app| {
                        let is_current = app.ask.streaming_id.as_deref() == Some(req_id.as_str());
                        if is_current {
                            app.ask.streaming_id = None;
                            if let Err(err) = res {
                                if app.ask.messages.last().is_some_and(|m| !m.is_user && m.content.is_empty()) {
                                    app.ask.messages.pop();
                                }
                                app.ask.error = Some(match err.as_str() {
                                    "no-key" => "No API key saved for this provider.".into(),
                                    other => other.to_string(),
                                });
                            }
                        }
                        app.needs_render = true;
                    });
                });
            }
            Action::AskCopyMsg(idx) => {
                if let Some(m) = self.ask.messages.get(idx) {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(m.content.clone());
                        self.ask.copied_msg = Some((idx, Instant::now() + Duration::from_millis(1200)));
                    }
                }
            }
            // Convert
            Action::ConvertMode(units) => {
                self.convert.units_mode = units;
                self.select_popup = None;
            }
            Action::ConvertTarget(t) => self.convert.target = Some(t),
            Action::ConvertSize(sz) => self.convert.size = sz,
            Action::ConvertQuality(q) => self.convert.quality = q.clamp(10.0, 100.0),
            Action::ConvertStart => {
                let Some(target) = self.convert.target.clone() else { return };
                if self.convert.files.is_empty() || self.convert.busy {
                    return;
                }
                self.convert.busy = true;
                let paths: Vec<String> = self.convert.files.iter().map(|f| f.path.clone()).collect();
                let quality = Some(self.convert.quality.round().clamp(10.0, 100.0) as u8);
                let max_size = (self.convert.size > 0).then_some(self.convert.size);
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = convert::convert_files(paths, target, quality, max_size).await;
                    ctx.dispatch(move |app| {
                        app.convert.busy = false;
                        app.convert.results = Some(res);
                        app.convert.scroll_y = 0.0;
                        app.needs_render = true;
                    });
                });
            }
            Action::ConvertClear => {
                if self.convert.busy {
                    return;
                }
                self.convert.files.clear();
                self.convert.results = None;
                self.convert.target = None;
            }
            Action::ConvertReveal(p) => {
                let _ = convert::reveal_file(p);
            }
            Action::ConvertReset => {
                if self.convert.busy {
                    return;
                }
                self.convert.results = None;
                self.convert.files.clear();
                self.convert.target = None;
            }
            Action::UnitCategory(cat) => {
                let (f, t) = crate::views::convert::default_unit_pair(&cat);
                self.convert.unit_cat = cat;
                self.convert.unit_from = f.into();
                self.convert.unit_to = t.into();
                self.select_popup = None;
            }
            Action::UnitSwap => {
                std::mem::swap(&mut self.convert.unit_from, &mut self.convert.unit_to);
            }
            Action::UnitSelectFromOpen => self.open_unit_select(true),
            Action::UnitSelectToOpen => self.open_unit_select(false),
            Action::UnitPickFrom(u) => {
                self.convert.unit_from = u;
                self.select_popup = None;
            }
            Action::UnitPickTo(u) => {
                self.convert.unit_to = u;
                self.select_popup = None;
            }
            // Trading
            Action::TradingRange(r) => {
                self.persisted.trading_range = r;
                self.save_persisted();
            }
            Action::TradingRefresh => self.fetch_trading(true),
            // Usage
            Action::UsageRefresh => self.fetch_usage(true),
            // Weather
            Action::WeatherOpenSearch => {
                self.weather.searching = true;
                self.weather.query.clear();
                self.weather.results.clear();
                self.focus_input(Some("weather:q".into()));
            }
            Action::WeatherCancelSearch => {
                self.weather.searching = false;
                self.settings_ui.weather_searching = false;
                self.weather.results.clear();
                self.weather.search_due_at = None;
                self.focus_input(None);
            }
            Action::WeatherDetectIp => {
                self.detect_weather_ip(true);
            }
            Action::WeatherPickPlace(i) => {
                if let Some(p) = self.weather.results.get(i).cloned() {
                    self.persisted.settings.weather = Some(WeatherPlace {
                        name: p.name,
                        lat: p.lat,
                        lon: p.lon,
                        auto: false,
                    });
                    self.save_persisted();
                    self.weather.searching = false;
                    self.settings_ui.weather_searching = false;
                    self.weather.results.clear();
                    self.focus_input(None);
                    self.fetch_weather_if_needed(true);
                }
            }
            // Discord
            Action::DiscordAction(act) => {
                discord::discord_action(act, &self.ctx.discord);
            }
            // Vault
            Action::VaultKind(totp) => {
                self.vault.totp_tab = totp;
                self.vault.scroll_y = 0.0;
                self.vault.confirm_delete_id = None;
            }
            Action::VaultToggleLock => {
                let unlocked = self.vault.status.as_ref().is_some_and(|s| s.unlocked);
                if unlocked {
                    vault::vault_lock(&self.ctx);
                    self.vault.revealed.clear();
                    self.vault.codes.clear();
                    self.refresh_vault_status(true);
                } else {
                    self.begin_vault_unlock(Some(VaultRetry::ToggleUnlock));
                }
            }
            Action::VaultOpenAdd => {
                self.vault.pin_error = None;
                if self.vault.totp_tab {
                    self.vault.totp_name.clear();
                    self.vault.totp_account.clear();
                    self.vault.totp_secret.clear();
                    self.vault.totp_show_secret = false;
                    self.vault.totp_scan = None;
                    self.vault.totp_scan_err = None;
                    self.vault.screen = VaultScreen::TotpForm;
                    self.focus_input(Some("vt:name".into()));
                } else {
                    self.vault.pw_edit_id = None;
                    self.vault.pw_name.clear();
                    self.vault.pw_user.clear();
                    self.vault.pw_secret.clear();
                    self.vault.pw_generated = false;
                    self.vault.pw_show_secret = false;
                    self.vault.screen = VaultScreen::PasswordForm;
                    self.focus_input(Some("vp:name".into()));
                }
            }
            Action::VaultReset => {
                let sticky = self.vault.status.as_ref().is_some_and(|s| s.unreadable);
                if sticky && !self.vault.confirm_reset_sticky {
                    self.vault.confirm_reset_sticky = true;
                    return;
                }
                let confirmed = (sticky && self.vault.confirm_reset_sticky)
                    || self
                        .vault
                        .confirm_reset_at
                        .is_some_and(|u| u > Instant::now());
                if !confirmed {
                    self.vault.confirm_reset_at = Some(Instant::now() + Duration::from_secs(4));
                    return;
                }
                self.vault.confirm_reset_at = None;
                self.vault.confirm_reset_sticky = false;
                let _ = vault::vault_reset(&self.ctx);
                self.vault.revealed.clear();
                self.vault.codes.clear();
                self.vault.screen = VaultScreen::List;
                self.refresh_vault_status(false);
            }
            Action::VaultCancelFlow => {
                self.vault.screen = VaultScreen::List;
                self.vault.pending_retry = None;
                self.vault.pin_input.clear();
                self.vault.pin_error = None;
                self.vault.hello_error = None;
                self.vault.settings_pin_step = None;
                self.vault.confirm_reset_sticky = false;
                self.focus_input(None);
            }
            Action::VaultHelloRetry => self.trigger_hello_unlock(),
            Action::VaultReveal(id) => {
                if self.vault.revealed.remove(&id).is_some() {
                    return;
                }
                self.vault_reveal_inner(id);
            }
            Action::VaultCopy(id, field) => self.vault_copy_inner(id, field),
            Action::VaultEdit(id) => self.vault_edit_inner(id),
            Action::VaultDelete(id) => self.vault_delete_inner(id),
            Action::VaultSavePassword => self.vault_save_pw_inner(),
            Action::VaultGeneratePassword => {
                let prefs = &self.persisted.vault_generator;
                let pw = crate::views::vault::generate_password(prefs.length, prefs.digits, prefs.symbols);
                self.vault.pw_secret.set(&pw);
                self.vault.pw_generated = true;
                self.vault.pw_show_secret = true;
            }
            Action::VaultGenDigitsToggle => {
                self.persisted.vault_generator.digits = !self.persisted.vault_generator.digits;
                self.save_persisted();
            }
            Action::VaultGenSymbolsToggle => {
                self.persisted.vault_generator.symbols = !self.persisted.vault_generator.symbols;
                self.save_persisted();
            }
            Action::VaultGenLength(len) => {
                self.persisted.vault_generator.length = (len.round() as usize).clamp(8, 64);
                self.save_persisted();
            }
            Action::VaultScanQr => {
                if self.vault.totp_busy {
                    return;
                }
                self.vault.totp_busy = true;
                self.vault.totp_scan_err = None;
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = vault::vault_scan(ctx.clone()).await;
                    ctx.dispatch(move |app| {
                        app.vault.totp_busy = false;
                        match res {
                            Ok(scan) => {
                                if !scan.issuer.is_empty() && app.vault.totp_name.text.trim().is_empty() {
                                    app.vault.totp_name.set(&scan.issuer);
                                }
                                if !scan.account.is_empty() && app.vault.totp_account.text.trim().is_empty() {
                                    app.vault.totp_account.set(&scan.account);
                                }
                                app.vault.totp_scan = Some(scan);
                                app.vault.totp_scan_err = None;
                            }
                            Err(e) => {
                                app.vault.totp_scan_err = Some(crate::views::vault::vault_error_text(&e).to_string());
                            }
                        }
                        app.needs_render = true;
                    });
                });
            }
            Action::VaultDiscardScan => {
                vault::vault_discard_scan(&self.ctx);
                self.vault.totp_scan = None;
                self.vault.totp_scan_err = None;
            }
            Action::VaultSaveTotp => self.vault_save_totp_inner(),
            // Apps
            Action::AppsClearQuery => {
                self.apps.query.clear();
                self.apps.selected_idx = 0;
                self.apps.scroll_y = 0.0;
                self.update_shape_targets(false);
            }
            Action::AppsAdd => {
                if self.apps.picking {
                    return;
                }
                self.apps.picking = true;
                self.ctx.display.set_dialog_open(true);
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = apps::pick_app_file(ctx.clone()).await;
                    ctx.dispatch(move |app| {
                        app.apps.picking = false;
                        app.ctx.display.set_dialog_open(false);
                        if let Ok(Some(picked)) = res {
                            let id = normalize_app_path(&picked.target_path);
                            if !app.persisted.apps_added.iter().any(|a| a.id == id) {
                                app.persisted.apps_added.push(AddedApp {
                                    id: id.clone(),
                                    name: picked.name,
                                    target_path: picked.target_path,
                                    lnk_path: picked.lnk_path,
                                    kind: picked.kind,
                                });
                                app.save_persisted();
                                app.sync_added_apps_backend();
                            }
                            app.apps.notice = None;
                            app.update_shape_targets(false);
                        }
                        app.needs_render = true;
                    });
                });
            }
            Action::AppsLaunch(id) => {
                match apps::launch_app(id.clone(), &self.ctx.apps) {
                    Ok(()) => {
                        self.persisted.apps_recent.retain(|x| x != &id);
                        self.persisted.apps_recent.insert(0, id);
                        self.persisted.apps_recent.truncate(12);
                        self.save_persisted();
                        self.close_notch(false);
                    }
                    Err(e) => {
                        self.apps.notice = Some((e, Instant::now() + Duration::from_secs(4)));
                        self.update_shape_targets(false);
                    }
                }
            }
            Action::AppsTogglePin(id) => {
                if let Some(pos) = self.persisted.apps_pinned.iter().position(|x| x == &id) {
                    self.persisted.apps_pinned.remove(pos);
                } else {
                    self.persisted.apps_pinned.push(id);
                }
                self.save_persisted();
            }
            Action::AppsRemoveAdded(id) => {
                self.persisted.apps_added.retain(|a| a.id != id);
                self.persisted.apps_pinned.retain(|x| x != &id);
                self.persisted.apps_recent.retain(|x| x != &id);
                self.save_persisted();
                self.sync_added_apps_backend();
                self.update_shape_targets(false);
            }
            // Launchpad
            Action::LpOpenAdd => {
                self.launchpad.form_open = true;
                self.launchpad.edit_id = None;
                self.launchpad.f_title.clear();
                self.launchpad.f_target.clear();
                self.launchpad.f_group.clear();
                self.launchpad.f_icon = None;
                self.launchpad.f_icon_label.clear();
                self.launchpad.f_source_app_id = None;
                self.launchpad.f_error = None;
                self.launchpad.f_target_status = "idle".into();
                self.launchpad.f_suggestions_open = false;
                self.focus_input(Some("lp:title".into()));
                self.update_shape_targets(false);
            }
            Action::LpLaunch(id) => {
                if let Some(entry) = self.persisted.launchpad.iter().find(|e| e.id == id).cloned() {
                    if let Err(e) = apps::launch_target(entry.target, entry.kind) {
                        self.launchpad.notice = Some((e, Instant::now() + Duration::from_secs(4)));
                    } else {
                        self.close_notch(false);
                    }
                }
            }
            Action::LpEdit(id) => {
                if let Some(entry) = self.persisted.launchpad.iter().find(|e| e.id == id).cloned() {
                    self.launchpad.form_open = true;
                    self.launchpad.edit_id = Some(entry.id);
                    self.launchpad.f_title.set(&entry.title);
                    self.launchpad.f_target.set(&entry.target);
                    self.launchpad.f_group.set(entry.group.as_deref().unwrap_or(""));
                    self.launchpad.f_icon = entry.icon;
                    self.launchpad.f_icon_label = if self.launchpad.f_icon.is_some() {
                        "Custom icon".into()
                    } else {
                        String::new()
                    };
                    self.launchpad.f_source_app_id = entry.source_app_id;
                    self.launchpad.f_error = None;
                    self.launchpad.f_target_status = "valid".into();
                    self.launchpad.f_suggestions_open = false;
                    self.focus_input(Some("lp:title".into()));
                    self.update_shape_targets(false);
                }
            }
            Action::LpRunAdmin(id) => {
                if let Some(entry) = self.persisted.launchpad.iter().find(|e| e.id == id).cloned() {
                    let ctx = self.ctx.clone();
                    self.ctx.spawn_async(async move {
                        let _ = apps::launch_target_admin(entry.target, entry.kind, ctx.clone()).await;
                    });
                    self.close_notch(false);
                }
            }
            Action::LpDelete(id) => {
                self.persisted.launchpad.retain(|e| e.id != id);
                self.save_persisted();
            }
            Action::LpFormBrowseTarget => {
                if self.launchpad.f_picking {
                    return;
                }
                self.launchpad.f_picking = true;
                self.ctx.display.set_dialog_open(true);
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = apps::pick_launchpad_target(ctx.clone()).await;
                    ctx.dispatch(move |app| {
                        app.launchpad.f_picking = false;
                        app.ctx.display.set_dialog_open(false);
                        if let Ok(Some(picked)) = res {
                            if app.launchpad.f_title.text.trim().is_empty() {
                                app.launchpad.f_title.set(&picked.name);
                            }
                            app.launchpad.f_target.set(&picked.target_path);
                            app.launchpad.f_target_status = "valid".into();
                            app.launchpad.f_source_app_id = None;
                            let path_for_icon = picked.lnk_path.clone();
                            let ctx2 = app.ctx.clone();
                            app.ctx.spawn_async(async move {
                                if let Ok(Some(ic)) = apps::get_path_icon(path_for_icon).await {
                                    ctx2.dispatch(move |a| {
                                        if a.launchpad.f_icon.is_none() {
                                            a.launchpad.f_icon = Some(ic);
                                            a.launchpad.f_icon_label = "App icon".into();
                                        }
                                        a.needs_render = true;
                                    });
                                }
                            });
                        }
                        app.needs_render = true;
                    });
                });
            }
            Action::LpFormBrowseIcon => {
                if self.launchpad.f_picking {
                    return;
                }
                self.launchpad.f_picking = true;
                self.ctx.display.set_dialog_open(true);
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = apps::pick_launchpad_icon(ctx.clone()).await;
                    ctx.dispatch(move |app| {
                        app.launchpad.f_picking = false;
                        app.ctx.display.set_dialog_open(false);
                        if let Ok(Some(data_url)) = res {
                            app.launchpad.f_icon = Some(data_url);
                            app.launchpad.f_icon_label = "Custom image".into();
                        }
                        app.needs_render = true;
                    });
                });
            }
            Action::LpFormClearIcon => {
                self.launchpad.f_icon = None;
                self.launchpad.f_icon_label.clear();
            }
            Action::LpFormPickSuggestion(i) => {
                let q = self.launchpad.f_title.text.clone();
                let matches = crate::views::launchpad::rank_app_suggestions(self.merged_apps(), &q);
                if let Some(a) = matches.get(i).cloned() {
                    self.launchpad.f_title.set(&a.name);
                    let path = if a.kind == "lnk" && !a.lnk_path.is_empty() {
                        a.lnk_path.clone()
                    } else {
                        a.target_path.clone()
                    };
                    self.launchpad.f_target.set(&path);
                    self.launchpad.f_source_app_id = Some(a.id.clone());
                    self.launchpad.f_target_status = "valid".into();
                    self.launchpad.f_suggestions_open = false;
                    if let Some(Some(ic)) = self.apps.icons.get(&a.id).cloned() {
                        self.launchpad.f_icon = Some(ic);
                        self.launchpad.f_icon_label = "App icon".into();
                    }
                }
            }
            Action::LpFormCancel => {
                self.launchpad.form_open = false;
                self.launchpad.f_suggestions_open = false;
                self.focus_input(None);
                self.update_shape_targets(false);
            }
            Action::LpFormSubmit => {
                if self.launchpad.f_picking || self.launchpad.f_submitting {
                    return;
                }
                let title = self.launchpad.f_title.text.trim().to_string();
                let target = self.launchpad.f_target.text.trim().to_string();
                if title.is_empty() {
                    self.launchpad.f_error = Some("Enter a title.".into());
                    return;
                }
                if target.is_empty() {
                    self.launchpad.f_error = Some("Enter a target path or URL.".into());
                    return;
                }
                if self.launchpad.f_target_status != "valid" && !apps::check_launchpad_target(target.clone()) {
                    self.launchpad.f_target_status = "invalid".into();
                    self.launchpad.f_error = Some("File no longer exists or URL is invalid.".into());
                    return;
                }
                let lower = target.to_ascii_lowercase();
                let kind = if lower.starts_with("http://") || lower.starts_with("https://") {
                    "url".to_string()
                } else if lower.ends_with(".lnk") {
                    "lnk".to_string()
                } else {
                    "exe".to_string()
                };
                let group = {
                    let g = self.launchpad.f_group.text.trim();
                    if g.is_empty() { None } else { Some(g.to_string()) }
                };
                if let Some(eid) = self.launchpad.edit_id.take() {
                    if let Some(e) = self.persisted.launchpad.iter_mut().find(|e| e.id == eid) {
                        e.title = title;
                        e.target = target;
                        e.kind = kind;
                        e.group = group;
                        e.icon = self.launchpad.f_icon.clone();
                        e.source_app_id = self.launchpad.f_source_app_id.clone();
                    }
                } else {
                    self.persisted.launchpad.push(LaunchpadEntry {
                        id: new_uuid(),
                        title,
                        target,
                        kind,
                        icon: self.launchpad.f_icon.clone(),
                        source_app_id: self.launchpad.f_source_app_id.clone(),
                        group,
                        created_at: now_ms(),
                    });
                }
                self.save_persisted();
                self.launchpad.form_open = false;
                self.launchpad.f_suggestions_open = false;
                self.focus_input(None);
                self.update_shape_targets(false);
            }
            // Settings
            Action::SettingsPage(page) => {
                self.settings_ui.page = page;
                self.settings_ui.scroll_y = 0.0;
                self.select_popup = None;
            }
            Action::SettingsSetOpenMode(m) => {
                self.persisted.settings.open_mode = m;
                self.save_persisted();
            }
            Action::SettingsSetHoverDelay(d) => {
                self.persisted.settings.hover_delay = d;
                self.save_persisted();
            }
            Action::SettingsToggleAutostart => {
                let next = !self.settings_ui.autostart;
                if autostart::set_enabled(next).is_ok() {
                    self.settings_ui.autostart = next;
                }
            }
            Action::SettingsSetDesign(d) => {
                self.persisted.settings.design = d;
                self.save_persisted();
            }
            Action::SettingsSetClockFormat(fmt) => {
                self.persisted.settings.units.clock = fmt;
                self.save_persisted();
            }
            Action::SettingsToggleClockWhileMusic => {
                self.persisted.settings.clock_while_music =
                    !self.persisted.settings.clock_while_music;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::SettingsSetVisibility(v) => {
                self.persisted.settings.display.visibility = v;
                self.save_persisted();
                self.sync_settings_side_effects();
                self.update_shape_targets(false);
            }
            Action::SettingsOpenMonitorSelect => {
                self.refresh_monitors();
                let mut opts = vec![SelectOption {
                    label: "Primary monitor".into(),
                    action: Action::SettingsPickMonitor(None),
                    selected: self.persisted.settings.display.monitor.is_none(),
                    icon: None,
                }];
                for m in &self.settings_ui.monitors {
                    let lbl = format!(
                        "{} ({}×{}){}",
                        m.name,
                        m.width,
                        m.height,
                        if m.primary { " · Primary" } else { "" }
                    );
                    opts.push(SelectOption {
                        label: lbl,
                        action: Action::SettingsPickMonitor(Some(m.name.clone())),
                        selected: self.persisted.settings.display.monitor.as_deref() == Some(&m.name),
                        icon: None,
                    });
                }
                let anchor = self
                    .ui
                    .hits
                    .iter()
                    .rev()
                    .find(|z| z.id == "st:mon")
                    .map(|z| z.rect)
                    .unwrap_or_else(|| Rect::new(400.0, 220.0, 160.0, 28.0));
                self.select_popup = Some(SelectPopup {
                    id: "st:mon".into(),
                    anchor,
                    options: opts,
                    scroll: 0.0,
                });
            }
            Action::SettingsPickMonitor(mon) => {
                self.persisted.settings.display.monitor = mon;
                self.save_persisted();
                self.sync_settings_side_effects();
                self.select_popup = None;
            }
            Action::SettingsResetOffset => {
                self.persisted.settings.display.offset = 0.0;
                self.save_persisted();
                self.sync_settings_side_effects();
            }
            Action::SettingsSetIdleStyle(st) => {
                self.persisted.settings.display.idle_style = st;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::SettingsToggleFocusMode => {
                let next = !self.persisted.focus_mode;
                self.persisted.focus_mode = next;
                self.save_persisted();
                if next {
                    self.close_notch(true);
                }
                self.sync_audio_loopback();
                self.sync_hit_test();
                self.update_shape_targets(false);
            }
            Action::SettingsSetFocusStyle(fs) => {
                self.persisted.settings.display.focus_style = fs;
                self.save_persisted();
                self.update_shape_targets(false);
            }
            Action::SettingsSetGamingMode(gm) => {
                self.persisted.settings.gaming.mode = gm;
                self.save_persisted();
                self.sync_settings_side_effects();
                self.update_shape_targets(false);
            }
            Action::SettingsUnlockFps => {
                if self.settings_ui.fps_unlock_state == "busy" {
                    return;
                }
                self.settings_ui.fps_unlock_state = "busy".into();
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = fps::fps_unlock().await;
                    ctx.dispatch(move |app| {
                        app.settings_ui.fps_unlock_state = res.into();
                        app.needs_render = true;
                    });
                });
            }
            Action::SettingsTogglePrivacyDots => {
                self.persisted.settings.privacy_dots = !self.persisted.settings.privacy_dots;
                self.save_persisted();
            }
            Action::SettingsTogglePresentation => {
                self.toggle_presentation();
            }
            Action::SettingsTogglePresentationAuto => {
                self.persisted.settings.presentation.auto =
                    !self.persisted.settings.presentation.auto;
                if !self.persisted.settings.presentation.auto {
                    self.system.privacy_snoozed = false;
                }
                self.save_persisted();
            }
            Action::SettingsToggleTool(id) => {
                let enabled_count = self.persisted.settings.tools.iter().filter(|x| x.enabled).count();
                let mut changed = false;
                if let Some(t) = self.persisted.settings.tools.iter_mut().find(|t| t.id == id) {
                    if t.enabled && enabled_count <= 1 {
                        return;
                    }
                    t.enabled = !t.enabled;
                    changed = true;
                }
                if changed {
                    self.save_persisted();
                    self.sync_settings_side_effects();
                }
            }
            Action::SettingsToggleLyrics => {
                self.persisted.settings.show_lyrics = !self.persisted.settings.show_lyrics;
                self.save_persisted();
                if self.persisted.settings.show_lyrics {
                    self.maybe_fetch_lyrics();
                }
            }
            Action::SettingsWeatherMode(auto) => {
                if auto {
                    self.settings_ui.weather_searching = false;
                    self.detect_weather_ip(true);
                } else {
                    self.settings_ui.weather_searching = true;
                    self.weather.query.clear();
                    self.weather.results.clear();
                    self.focus_input(Some("weather:q".into()));
                }
            }
            Action::SettingsTempUnit(u) => {
                self.persisted.settings.units.temp = u;
                self.save_persisted();
            }
            Action::SettingsWeatherToggleCity => {
                self.settings_ui.weather_searching = !self.settings_ui.weather_searching;
                if self.settings_ui.weather_searching {
                    self.weather.query.clear();
                    self.weather.results.clear();
                    self.focus_input(Some("weather:q".into()));
                }
            }
            Action::SettingsAlarmPreviewToggle => {
                if audio_alarm::alarm_ringing() {
                    audio_alarm::stop_alarm();
                    self.settings_ui.alarm_preview_until = None;
                } else {
                    let a = &self.persisted.settings.alarm;
                    audio_alarm::play_alarm(a.sound, a.volume, 0);
                    self.settings_ui.alarm_preview_until = Some(Instant::now() + Duration::from_secs(3));
                }
            }
            Action::SettingsAlarmSelectOpen => {
                let cur = self.persisted.settings.alarm.sound;
                let opts = audio_alarm::AlarmSound::ALL
                    .iter()
                    .map(|&s| SelectOption {
                        label: s.label().to_string(),
                        action: Action::SettingsAlarmPick(s),
                        selected: s == cur,
                        icon: None,
                    })
                    .collect();
                let anchor = self
                    .ui
                    .hits
                    .iter()
                    .rev()
                    .find(|z| z.id == "st:asnd")
                    .map(|z| z.rect)
                    .unwrap_or_else(|| Rect::new(380.0, 220.0, 180.0, 28.0));
                self.select_popup = Some(SelectPopup {
                    id: "st:alarm".into(),
                    anchor,
                    options: opts,
                    scroll: 0.0,
                });
            }
            Action::SettingsAlarmPick(s) => {
                self.persisted.settings.alarm.sound = s;
                self.save_persisted();
                self.select_popup = None;
            }
            Action::SettingsAlarmVolume(v) => {
                self.persisted.settings.alarm.volume = (v / 100.0).clamp(0.05, 1.0);
                self.save_persisted();
            }
            Action::SettingsAlarmDuration(d) => {
                self.persisted.settings.alarm.duration = d;
                self.save_persisted();
            }
            Action::SettingsVaultSetup => {
                self.set_tab("vault");
                self.vault.screen = VaultScreen::Setup1;
                self.vault.pin_input.clear();
                self.vault.pin_error = None;
                self.focus_input(Some("vault:pin".into()));
            }
            Action::SettingsVaultToggleHello => {
                let enabled = self.vault.status.as_ref().is_some_and(|s| s.hello);
                let retry = if enabled {
                    VaultRetry::SettingsHelloDisable
                } else {
                    VaultRetry::SettingsHelloEnable
                };
                if !self.vault.status.as_ref().is_some_and(|s| s.unlocked) {
                    self.begin_vault_unlock(Some(retry));
                    return;
                }
                let ctx = self.ctx.clone();
                self.ctx.spawn_async(async move {
                    let res = if enabled {
                        vault::vault_hello_disable(ctx.clone()).await
                    } else {
                        vault::vault_hello_enable(ctx.clone()).await
                    };
                    ctx.dispatch(move |app| {
                        if let Err(e) = res {
                            app.vault.hello_error = Some(crate::views::vault::vault_error_text(&e).to_string());
                        }
                        app.refresh_vault_status(true);
                    });
                });
            }
            Action::SettingsVaultTogglePinPw => {
                if let Some(st) = self.vault.status.clone() {
                    self.vault_set_options(!st.pin_passwords, st.pin_totp);
                }
            }
            Action::SettingsVaultTogglePinTotp => {
                if let Some(st) = self.vault.status.clone() {
                    self.vault_set_options(st.pin_passwords, !st.pin_totp);
                }
            }
            Action::SettingsVaultChangePin => {
                self.vault.pin_input.clear();
                self.vault.pin_error = None;
                self.vault.settings_pin_notice = None;
                let unlocked = self.vault.status.as_ref().is_some_and(|s| s.unlocked);
                self.vault.settings_pin_step = Some(if unlocked {
                    VaultSettingsPinStep::NewPin
                } else {
                    VaultSettingsPinStep::Unlock
                });
                self.focus_input(Some("vault:pin".into()));
            }
            Action::SettingsVaultReset => {
                let ok = self
                    .vault
                    .settings_confirm_reset_at
                    .is_some_and(|u| u > Instant::now());
                if !ok {
                    self.vault.settings_confirm_reset_at = Some(Instant::now() + Duration::from_secs(4));
                    return;
                }
                self.vault.settings_confirm_reset_at = None;
                let _ = vault::vault_reset(&self.ctx);
                self.vault.revealed.clear();
                self.vault.codes.clear();
                self.refresh_vault_status(false);
            }
            Action::SettingsAskProvider(p) => {
                self.persisted.settings.ask.provider = p;
                let cfg = self.persisted.settings.ask.config(p);
                self.settings_ui.ask_base_url.set(&cfg.base_url);
                self.settings_ui.ask_model.set(&cfg.model);
                self.save_persisted();
            }
            Action::SettingsAskEffort(e) => {
                let p = self.persisted.settings.ask.provider;
                self.persisted.settings.ask.config_mut(p).effort = e;
                self.save_persisted();
            }
            Action::SettingsUsageToggle(id) => {
                let u = &mut self.persisted.settings.usage;
                match id.as_str() {
                    "claude" => u.claude = !u.claude,
                    "codex" => u.codex = !u.codex,
                    "gemini" => u.gemini = !u.gemini,
                    "cursor" => u.cursor = !u.cursor,
                    _ => {}
                }
                self.save_persisted();
                self.fetch_usage(true);
            }
            Action::SettingsDiscordSaveClientId => {
                self.persisted.settings.discord.client_id =
                    self.settings_ui.discord_client_id.text.trim().to_string();
                self.save_persisted();
                self.sync_settings_side_effects();
            }
            Action::SettingsTradingEnv(env) => {
                self.persisted.settings.trading.env = env;
                self.save_persisted();
                self.fetch_trading(true);
            }
            Action::SettingsSecretSaveOrDelete(name) => {
                let val = self
                    .settings_ui
                    .secret_buf
                    .get(&name)
                    .map(|b| b.text.trim().to_string())
                    .unwrap_or_default();
                if !val.is_empty() {
                    if secrets::secret_set(name.clone(), val).is_ok() {
                        if let Some(b) = self.settings_ui.secret_buf.get_mut(&name) {
                            b.clear();
                        }
                        self.settings_ui.secret_has.insert(name.clone(), true);
                        self.settings_ui
                            .secret_saved_until
                            .insert(name.clone(), Instant::now() + Duration::from_millis(1600));
                        if name == "discord.secret" {
                            self.sync_settings_side_effects();
                        } else if name.starts_with("t212.") {
                            self.fetch_trading(true);
                        }
                    }
                } else {
                    if secrets::secret_delete(name.clone()).is_ok() {
                        self.settings_ui.secret_has.insert(name.clone(), false);
                        if name == "discord.secret" {
                            self.sync_settings_side_effects();
                        } else if name.starts_with("t212.") {
                            self.fetch_trading(true);
                        }
                    }
                }
            }
            Action::SettingsSecretToggleEye(name) => {
                if !self.settings_ui.secret_reveal.remove(&name) {
                    self.settings_ui.secret_reveal.insert(name);
                }
            }
            Action::FocusInput(id) => {
                self.focus_input(Some(id));
            }
            Action::ToggleFieldEye(id) => {
                if id == "vp:pass" {
                    let next = !(self.vault.pw_generated || self.vault.pw_show_secret);
                    self.vault.pw_generated = false;
                    self.vault.pw_show_secret = next;
                } else if id == "vt:sec" {
                    self.vault.totp_show_secret = !self.vault.totp_show_secret;
                } else if let Some(sec) = id.strip_prefix("sec:") {
                    if !self.settings_ui.secret_reveal.remove(sec) {
                        self.settings_ui.secret_reveal.insert(sec.to_string());
                    }
                }
            }
            Action::ClosePopup => {
                self.select_popup = None;
                self.context_menu = None;
            }
        }
    }

    // ---------- Pointer & Scroll Input ----------

    pub fn handle_pointer_move(&mut self, x: f32, y: f32) {
        self.ui.mx = x;
        self.ui.my = y;
        if self.sticky_min_h.is_some() && self.status == NotchStatus::Open {
            let (_, cur_h) = self.active_tab_size();
            if y <= cur_h + hit_test::HIT_PAD_BOTTOM - 2.0 {
                self.sticky_min_h = None;
                self.refresh_hit_rect();
                self.sync_hit_test();
            }
        }

        // Window drag offset update
        if self.dragging_window {
            let mut pt = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
            }
            if let Some((sx, sy)) = self.win_drag_start_cursor {
                if ((pt.x - sx) as f64).hypot((pt.y - sy) as f64) > 4.0 {
                    self.win_drag_moved = true;
                    self.triple_click = hit_test::ClickState::default();
                }
                let scale = self
                    .ctx
                    .hwnd()
                    .map(display::monitor_scale_for_hwnd)
                    .unwrap_or(1.0);
                let dx = (pt.x - sx) as f64 / scale as f64;
                let max_off = self
                    .ctx
                    .hwnd()
                    .map(|h| {
                        let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
                            cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        let mon = unsafe {
                            windows::Win32::Graphics::Gdi::MonitorFromWindow(
                                h,
                                windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                            )
                        };
                        if unsafe { windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() } {
                            let mon_w = (mi.rcMonitor.right - mi.rcMonitor.left) as f64 / scale as f64;
                            ((mon_w - 760.0) * 0.5).max(0.0)
                        } else {
                            1600.0
                        }
                    })
                    .unwrap_or(1600.0);
                let next = (self.win_drag_start_offset + dx).clamp(-max_off, max_off);
                if (next - self.win_drag_last_offset).abs() >= 1.0 {
                    self.win_drag_last_offset = next;
                    self.persisted.settings.display.offset = next;
                    display::display_apply(
                        display::Config {
                            hide_fullscreen: self.persisted.settings.display.visibility
                                == VisibilityMode::HideFullscreen,
                            monitor: self.persisted.settings.display.monitor.clone(),
                            offset: next,
                            gaming: self.persisted.settings.gaming.mode != GamingMode::Off,
                        },
                        &self.ctx,
                    );
                }
            }
            self.needs_render = true;
            return;
        }

        // Active slider drag
        if let Some((ref id, rect, min, max, step, ref target)) = self.active_slider.clone() {
            let _ = id;
            let val = slider_value_at(x, rect, min, max, step);
            self.apply_slider(target.clone(), val, false);
            self.needs_render = true;
            return;
        }

        // Launchpad tile reorder drag
        if let Some(mut drag) = self.lp_drag_pending.clone() {
            drag.cur_x = x;
            drag.cur_y = y;
            if !drag.active && (x - drag.start_x).hypot(y - drag.start_y) > 6.0 {
                drag.active = true;
            }
            if drag.active {
                self.reorder_launchpad_drag(&mut drag);
                self.launchpad.drag = Some(drag.clone());
            }
            self.lp_drag_pending = Some(drag);
            self.needs_render = true;
            return;
        }

        // Settings tool reorder drag
        if let Some(tid) = self.settings_ui.tool_drag_id.clone() {
            let dy = y - self.settings_ui.tool_drag_start_y;
            self.settings_ui.tool_drag_y = y;
            if dy.abs() > 4.0 {
                self.settings_ui.tool_drag_moved = true;
            }
            if self.settings_ui.tool_drag_moved {
                let delta_slots = (dy / self.tool_drag_row_h).round() as isize;
                if let Some(orig_idx) = self.tool_drag_orig.iter().position(|t| t.id == tid) {
                    let max_idx = self.tool_drag_orig.len().saturating_sub(1) as isize;
                    let target_idx = (orig_idx as isize + delta_slots).clamp(0, max_idx) as usize;
                    let mut list = self.tool_drag_orig.clone();
                    let item = list.remove(orig_idx);
                    list.insert(target_idx, item);
                    self.persisted.settings.tools = list;
                }
            }
            self.needs_render = true;
            return;
        }

        let top = self.ui.hit_test_top(x, y).cloned();
        let next_hover = top.as_ref().map(|z| z.id.clone());
        if next_hover != self.last_hovered_id {
            self.last_hovered_id = next_hover.clone();
            self.ui.hovered_id = next_hover;
            if let Some(tip) = top.as_ref().and_then(|z| z.tooltip.clone()) {
                if let Some(ref z) = top {
                    self.tooltip_state = Some(TooltipState {
                        id: z.id.clone(),
                        text: tip,
                        rect: z.rect,
                        since: Instant::now(),
                    });
                }
            } else {
                self.tooltip_state = None;
            }
            self.needs_render = true;
        }
        self.last_cursor = top
            .as_ref()
            .map(|z| z.cursor)
            .unwrap_or(CursorKind::Default);
    }

    pub fn handle_pointer_down(&mut self, x: f32, y: f32) {
        self.ui.mx = x;
        self.ui.my = y;
        if self.status == NotchStatus::Open {
            self.set_keyboard_focus(true);
        }
        let top = self.ui.hit_test_top(x, y).cloned();

        // Dismiss open select/context popups when clicking outside menu items (layer < 3)
        if (self.select_popup.is_some() || self.context_menu.is_some())
            && top.as_ref().is_none_or(|z| z.layer < 3)
        {
            self.triple_click = hit_test::ClickState::default();
            self.select_popup = None;
            self.context_menu = None;
            self.needs_render = true;
            return;
        }
        // Dismiss Launchpad suggestions dropdown when clicking outside suggestions/title
        if self.launchpad.f_suggestions_open
            && top.as_ref().is_none_or(|z| z.layer < 3 && z.id != "in:lp:title")
        {
            self.launchpad.f_suggestions_open = false;
            self.needs_render = true;
        }

        let Some(zone) = top else {
            self.triple_click = hit_test::ClickState::default();
            self.focus_input(None);
            return;
        };

        if zone.interactive {
            self.triple_click = hit_test::ClickState::default();
        }
        self.ui.pressed_id = Some(zone.id.clone());
        self.needs_render = true;

        match zone.kind {
            HitKind::DragHandle => {
                let mut pt = windows::Win32::Foundation::POINT::default();
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                }
                self.dragging_window = true;
                self.win_drag_start_cursor = Some((pt.x, pt.y));
                self.win_drag_start_offset = self.persisted.settings.display.offset;
                self.win_drag_last_offset = self.win_drag_start_offset;
                self.win_drag_moved = false;
                self.sync_hit_test();
            }
            HitKind::Slider { id, rect, min, max, step, on_change } => {
                let val = slider_value_at(x, rect, min, max, step);
                self.apply_slider(on_change.clone(), val, false);
                self.active_slider = Some((id, rect, min, max, step, on_change));
                self.sync_hit_test();
            }
            HitKind::LaunchpadTile(id) => {
                let ids: Vec<String> = self.persisted.launchpad.iter().map(|e| e.id.clone()).collect();
                let drag = LpDragState {
                    id,
                    orig_ids: ids.clone(),
                    draft_ids: ids,
                    start_x: x,
                    start_y: y,
                    cur_x: x,
                    cur_y: y,
                    active: false,
                    tile_x: zone.rect.x,
                    tile_y: zone.rect.y,
                    tile_w: zone.rect.w,
                    tile_h: zone.rect.h,
                };
                self.lp_drag_pending = Some(drag);
            }
            HitKind::ToolReorderRow(id) => {
                self.tool_drag_orig = self.persisted.settings.tools.clone();
                self.settings_ui.tool_drag_id = Some(id);
                self.settings_ui.tool_drag_start_y = y;
                self.settings_ui.tool_drag_y = y;
                self.tool_drag_origin_y = zone.rect.y;
                self.settings_ui.tool_drag_moved = false;
            }
            HitKind::Click(Action::FocusInput(fid)) => {
                self.focus_input(Some(fid));
            }
            HitKind::Click(_) | HitKind::RightClick(_) | HitKind::HoverId(_) => {
                // Handled on mouse up for proper press animation & click-cancel semantics
            }
        }
    }

    fn click_screen_px(&self, x: f32, y: f32) -> (f64, f64) {
        let mut pt = windows::Win32::Foundation::POINT::default();
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
            return (pt.x as f64, pt.y as f64);
        }
        let scale = self
            .ctx
            .hwnd()
            .map(display::monitor_scale_for_hwnd)
            .unwrap_or(1.0) as f64;
        (x as f64 * scale, y as f64 * scale)
    }

    fn register_non_interactive_click(&mut self, px: f64, py: f64) -> bool {
        let (gap_ms, max_dx, max_dy) = hit_test::system_click_params();
        let (next, fired) = hit_test::step_triple_click(
            self.triple_click,
            hit_test::monotonic_ms(),
            px,
            py,
            gap_ms,
            max_dx,
            max_dy,
        );
        self.triple_click = next;
        fired
    }

    pub fn handle_pointer_up(&mut self, x: f32, y: f32) {
        self.ui.mx = x;
        self.ui.my = y;
        let pressed = self.ui.pressed_id.take();
        self.needs_render = true;

        if self.dragging_window {
            let mut moved = self.win_drag_moved;
            let (px, py) = self.click_screen_px(x, y);
            if !moved {
                if let Some((sx, sy)) = self.win_drag_start_cursor {
                    moved = (px - sx as f64).hypot(py - sy as f64) > 4.0;
                }
            }
            let offset_changed = (self.win_drag_last_offset - self.win_drag_start_offset).abs() >= 1.0;
            self.dragging_window = false;
            self.win_drag_start_cursor = None;
            self.win_drag_moved = false;
            if moved || offset_changed {
                self.triple_click = hit_test::ClickState::default();
                self.save_persisted();
            } else if self.status == NotchStatus::Open && self.register_non_interactive_click(px, py) {
                self.handle_action(Action::EnterFocusMode);
                self.sync_hit_test();
                return;
            }
            self.sync_hit_test();
            self.schedule_leave_if_needed();
            return;
        }
        if let Some((_, _, _, _, _, target)) = self.active_slider.take() {
            match target {
                SliderTarget::MediaSeek => {
                    self.apply_slider(target, self.media.scrub_ratio, true);
                    self.media.scrubbing = false;
                }
                SliderTarget::VaultGenLen | SliderTarget::AlarmVolume => {
                    self.save_persisted();
                }
                _ => {}
            }
            self.overview.dragging_vol = false;
            self.sync_hit_test();
            self.schedule_leave_if_needed();
            return;
        }
        if let Some(drag) = self.lp_drag_pending.take() {
            self.launchpad.drag = None;
            if drag.active {
                let mut reordered = Vec::with_capacity(drag.draft_ids.len());
                for id in drag.draft_ids {
                    if let Some(e) = self.persisted.launchpad.iter().find(|x| x.id == id).cloned() {
                        reordered.push(e);
                    }
                }
                if reordered.len() == self.persisted.launchpad.len() {
                    self.persisted.launchpad = reordered;
                }
                self.launchpad.just_dragged = true;
                self.save_persisted();
                self.schedule_leave_if_needed();
            } else {
                self.handle_action(Action::LpLaunch(drag.id));
            }
            return;
        }
        if self.settings_ui.tool_drag_id.take().is_some() {
            if self.settings_ui.tool_drag_moved {
                self.save_persisted();
                self.sync_settings_side_effects();
            }
            self.settings_ui.tool_drag_moved = false;
            self.schedule_leave_if_needed();
            return;
        }

        if let Some(pid) = pressed {
            if let Some(zone) = self.ui.hit_test_top(x, y).cloned() {
                let same_zone = zone.id == pid || (pid == "notch-bg" && zone.id == "hdr-drag");
                if same_zone {
                    if !zone.interactive {
                        let (px, py) = self.click_screen_px(x, y);
                        if self.register_non_interactive_click(px, py) {
                            self.handle_action(Action::EnterFocusMode);
                            return;
                        }
                    } else {
                        self.triple_click = hit_test::ClickState::default();
                    }
                    if let HitKind::Click(act) = zone.kind {
                        if !matches!(act, Action::FocusInput(_)) {
                            if !matches!(act, Action::NotchClick | Action::TogglePin | Action::SettingsSecretSaveOrDelete(_)) {
                                if self.ui.focused_input.is_some()
                                    && !matches!(act, Action::AskSendOrStop | Action::TodoAdd | Action::TimerSubmitCustom | Action::LpFormSubmit | Action::WeatherPickPlace(_))
                                {
                                    // Keep focus on controls inside active forms
                                }
                            }
                            self.handle_action(act);
                        }
                    }
                }
            }
        }
    }

    pub fn handle_right_click(&mut self, x: f32, y: f32) {
        let had_popup = self.select_popup.take().is_some() || self.context_menu.take().is_some();
        if had_popup {
            self.needs_render = true;
        }
        let Some(zone) = self.ui.hit_test_top(x, y).cloned() else { return };
        if zone.id == "popup-backdrop" || zone.id == "ctx-backdrop" {
            return;
        }
        match zone.kind {
            HitKind::LaunchpadTile(id) => {
                let is_url = self
                    .persisted
                    .launchpad
                    .iter()
                    .find(|e| e.id == id)
                    .is_some_and(|e| e.kind == "url");
                let mut items = vec![ContextMenuItem {
                    label: "Edit".into(),
                    icon: IconId::PencilSimple,
                    action: Action::LpEdit(id.clone()),
                    danger: false,
                    divider_before: false,
                }];
                if !is_url {
                    items.push(ContextMenuItem {
                        label: "Run as Administrator".into(),
                        icon: IconId::ShieldCheck,
                        action: Action::LpRunAdmin(id.clone()),
                        danger: false,
                        divider_before: false,
                    });
                }
                items.push(ContextMenuItem {
                    label: "Add New App".into(),
                    icon: IconId::Plus,
                    action: Action::LpOpenAdd,
                    danger: false,
                    divider_before: false,
                });
                items.push(ContextMenuItem {
                    label: "Delete".into(),
                    icon: IconId::Trash,
                    action: Action::LpDelete(id),
                    danger: true,
                    divider_before: true,
                });
                self.context_menu = Some(ContextMenuPopup { x, y, items });
                self.needs_render = true;
            }
            HitKind::RightClick(Action::LpOpenAdd) => {
                self.context_menu = Some(ContextMenuPopup {
                    x,
                    y,
                    items: vec![ContextMenuItem {
                        label: "Add New App".into(),
                        icon: IconId::Plus,
                        action: Action::LpOpenAdd,
                        danger: false,
                        divider_before: false,
                    }],
                });
                self.needs_render = true;
            }
            _ => {}
        }
    }

    pub fn handle_wheel(&mut self, x: f32, y: f32, delta_y: f32, delta_x: f32) {
        let step = delta_y * 0.45;
        let step_x = delta_x * 0.45;
        for z in self.ui.scrolls.iter().rev() {
            if z.rect.contains(x, y) && z.id == "timer-clock" {
                if self.persisted.timer.ends_at.is_none() && delta_y.abs() > 0.1 {
                    let dir: i64 = if delta_y > 0.0 { 1 } else { -1 };
                    let cur_m = (self.persisted.timer.duration / 60).max(1) as i64;
                    let next_m = (cur_m + dir).clamp(1, 180) as u64;
                    let secs = next_m * 60;
                    let mode = self.persisted.timer.mode;
                    self.persisted.timer.set_custom(mode, Some(secs));
                    self.persisted.timer.duration = secs;
                    self.persisted.timer.remaining = secs as f64;
                    self.persisted.timer.finished = false;
                    self.save_persisted();
                    self.needs_render = true;
                }
                return;
            }
            if z.rect.contains(x, y) && z.max_scroll > 0.0 {
                let d = if z.horizontal {
                    if step_x.abs() > 0.1 { step_x } else { -step }
                } else {
                    -step
                };
                match z.id.as_str() {
                    "select-popup" => {
                        if let Some(p) = self.select_popup.as_mut() {
                            p.scroll = (p.scroll + d).clamp(0.0, z.max_scroll);
                        }
                    }
                    "todos" => self.todos.scroll = (self.todos.scroll + d).clamp(0.0, z.max_scroll),
                    "notes" => self.notes.buffer.scroll_y = (self.notes.buffer.scroll_y + d).clamp(0.0, z.max_scroll),
                    "clipboard" => self.clipboard.scroll_x = (self.clipboard.scroll_x + d).clamp(0.0, z.max_scroll),
                    "shelf" => self.shelf.scroll_x = (self.shelf.scroll_x + d).clamp(0.0, z.max_scroll),
                    "ask-list" => self.ask.scroll_y = (self.ask.scroll_y + d).clamp(0.0, z.max_scroll),
                    "convert-list" => self.convert.scroll_y = (self.convert.scroll_y + d).clamp(0.0, z.max_scroll),
                    "trading-pos" => self.trading.scroll_y = (self.trading.scroll_y + d).clamp(0.0, z.max_scroll),
                    "usage" => self.usage.scroll_x = (self.usage.scroll_x + d).clamp(0.0, z.max_scroll),
                    "vault-list" => self.vault.scroll_y = (self.vault.scroll_y + d).clamp(0.0, z.max_scroll),
                    "apps-list" => self.apps.scroll_y = (self.apps.scroll_y + d).clamp(0.0, z.max_scroll),
                    "lp-grid" => self.launchpad.scroll_y = (self.launchpad.scroll_y + d).clamp(0.0, z.max_scroll),
                    "settings-pane" => self.settings_ui.scroll_y = (self.settings_ui.scroll_y + d).clamp(0.0, z.max_scroll),
                    _ => continue,
                }
                self.needs_render = true;
                return;
            }
        }
    }

    // ---------- Keyboard Input ----------

    pub fn handle_key(&mut self, vk: u32, ctrl: bool, shift: bool, alt: bool) {
        const VK_BACK: u32 = 0x08;
        const VK_TAB: u32 = 0x09;
        const VK_RETURN: u32 = 0x0D;
        const VK_ESCAPE: u32 = 0x1B;
        const VK_END: u32 = 0x23;
        const VK_HOME: u32 = 0x24;
        const VK_LEFT: u32 = 0x25;
        const VK_UP: u32 = 0x26;
        const VK_RIGHT: u32 = 0x27;
        const VK_DOWN: u32 = 0x28;
        const VK_DELETE: u32 = 0x2E;
        const VK_A: u32 = 0x41;
        const VK_C: u32 = 0x43;
        const VK_P: u32 = 0x50;
        const VK_V: u32 = 0x56;
        const VK_X: u32 = 0x58;

        self.needs_render = true;
        self.ui.caret_blink_on = true;
        self.caret_blink_at = Instant::now();

        if vk == VK_ESCAPE {
            if self.select_popup.take().is_some() || self.context_menu.take().is_some() {
                return;
            }
            if self.dragging_window || self.active_slider.is_some() || self.settings_ui.tool_drag_id.is_some() {
                self.cancel_active_drags();
                return;
            }
            if self.lp_drag_pending.is_some() {
                self.cancel_active_drags();
                return;
            }
            if self.active_tab == "launchpad" && self.launchpad.f_suggestions_open {
                self.launchpad.f_suggestions_open = false;
                return;
            }
            if self.active_tab == "settings" && self.vault.settings_pin_step.is_some() {
                self.vault.settings_pin_step = None;
                self.vault.pin_input.clear();
                self.vault.pin_error = None;
                self.focus_input(None);
                return;
            }
            if (self.active_tab == "weather" && self.weather.searching)
                || (self.active_tab == "settings" && self.settings_ui.weather_searching)
            {
                self.weather.searching = false;
                self.settings_ui.weather_searching = false;
                self.weather.results.clear();
                self.focus_input(None);
                return;
            }
            if self.active_tab == "launchpad" && self.launchpad.form_open {
                self.handle_action(Action::LpFormCancel);
                return;
            }
            if self.active_tab == "vault" && self.vault.screen != VaultScreen::List {
                self.handle_action(Action::VaultCancelFlow);
                return;
            }
            if self.active_tab == "timer" && self.timer.editing_custom {
                self.handle_action(Action::TimerCancelCustom);
                return;
            }
            if self.active_tab == "clipboard" && self.clipboard.preview_id.is_some() {
                self.handle_action(Action::ClipClosePreview);
                return;
            }
            if self.active_tab == "apps" && !self.apps.query.text.is_empty() {
                self.handle_action(Action::AppsClearQuery);
                return;
            }
            self.close_notch(true);
            return;
        }

        // Alt+Left/Right always switches tabs
        if alt && (vk == VK_LEFT || vk == VK_RIGHT) {
            self.cycle_tab(vk == VK_RIGHT);
            return;
        }

        let pure_ctrl = is_pure_ctrl(ctrl, alt);

        // Paste files/images into Shelf or Convert, or scan QR in Vault TOTP form/list
        if pure_ctrl && vk == VK_V {
            if self.ui.focused_input.is_none() && matches!(self.active_tab.as_str(), "shelf" | "convert") {
                self.paste_files_into_active_tool();
                return;
            }
            if self.active_tab == "vault"
                && (self.vault.screen == VaultScreen::TotpForm
                    || (self.vault.totp_tab && self.vault.screen == VaultScreen::List && self.ui.focused_input.is_none()))
            {
                let has_img = self.ui.focused_input.is_none()
                    || (self.ui.focused_input.as_deref() != Some("vt:sec")
                        && arboard::Clipboard::new().and_then(|mut c| c.get_image()).is_ok());
                if has_img {
                    self.handle_action(Action::VaultScanQr);
                    return;
                }
            }
        }

        // Apps keyboard navigation
        if self.active_tab == "apps" && (vk == VK_UP || vk == VK_DOWN || vk == VK_RETURN || (pure_ctrl && vk == VK_P)) {
            let (_, all) = self.apps_sections();
            if all.is_empty() {
                return;
            }
            if vk == VK_UP {
                self.apps.selected_idx = self.apps.selected_idx.saturating_sub(1);
                return;
            }
            if vk == VK_DOWN {
                self.apps.selected_idx = (self.apps.selected_idx + 1).min(all.len() - 1);
                return;
            }
            let idx = self.apps.selected_idx.min(all.len() - 1);
            let id = all[idx].id.clone();
            if vk == VK_RETURN {
                self.handle_action(Action::AppsLaunch(id));
            } else {
                self.handle_action(Action::AppsTogglePin(id));
            }
            return;
        }

        // Focused text buffer editing
        if let Some(fid) = self.ui.focused_input.clone() {
            if vk == VK_RETURN {
                if fid == "ask:draft" && !shift {
                    self.handle_action(Action::AskSendOrStop);
                    return;
                } else if fid == "todo:draft" {
                    self.handle_action(Action::TodoAdd);
                    return;
                } else if fid == "timer:custom" {
                    self.handle_action(Action::TimerSubmitCustom);
                    return;
                } else if fid == "st:dc-id" {
                    self.handle_action(Action::SettingsDiscordSaveClientId);
                    return;
                } else if let Some(sec) = fid.strip_prefix("sec:") {
                    self.handle_action(Action::SettingsSecretSaveOrDelete(sec.to_string()));
                    return;
                } else if fid == "notes:body" || (fid == "ask:draft" && shift) {
                    if let Some(buf) = self.active_buffer_mut(&fid) {
                        buf.insert_char('\n');
                        self.on_buffer_changed(&fid);
                    }
                    return;
                } else if fid.starts_with("lp:") {
                    self.handle_action(Action::LpFormSubmit);
                    return;
                } else if fid.starts_with("vp:") {
                    self.handle_action(Action::VaultSavePassword);
                    return;
                } else if fid.starts_with("vt:") {
                    self.handle_action(Action::VaultSaveTotp);
                    return;
                }
            }
            if vk == VK_TAB {
                return;
            }
            let mut changed = false;
            let mut clip_copy: Option<String> = None;
            let mut clip_paste: Option<String> = None;
            if pure_ctrl && vk == VK_V {
                clip_paste = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok();
            }
            let is_masked = (fid == "vp:pass" && !(self.vault.pw_generated || self.vault.pw_show_secret))
                || (fid == "vt:sec" && !self.vault.totp_show_secret)
                || fid.strip_prefix("sec:").is_some_and(|s| !self.settings_ui.secret_reveal.contains(s));
            if let Some(buf) = self.active_buffer_mut(&fid) {
                match vk {
                    VK_BACK => changed = buf.backspace(),
                    VK_DELETE => changed = buf.delete_forward(),
                    VK_LEFT => buf.move_left(shift),
                    VK_RIGHT => buf.move_right(shift),
                    VK_HOME => buf.move_home(shift),
                    VK_END => buf.move_end(shift),
                    VK_A if pure_ctrl => buf.select_all(),
                    VK_C if pure_ctrl && !is_masked && buf.has_selection() => clip_copy = Some(buf.selected_text().to_string()),
                    VK_X if pure_ctrl && !is_masked && buf.has_selection() => {
                        clip_copy = Some(buf.selected_text().to_string());
                        changed = buf.delete_selection();
                    }
                    VK_V if pure_ctrl => {
                        if let Some(t) = clip_paste {
                            changed = buf.insert_str(&t);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(txt) = clip_copy {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(txt);
                }
            }
            if changed {
                self.on_buffer_changed(&fid);
            }
            return;
        }

        // Plain Left/Right tab switching (except apps/settings/timer)
        if !ctrl && !alt && (vk == VK_LEFT || vk == VK_RIGHT) {
            if !matches!(self.active_tab.as_str(), "apps" | "settings" | "timer") {
                self.cycle_tab(vk == VK_RIGHT);
                return;
            }
        }

        // Number keys 1..9 jump to enabled tools
        if !ctrl && !alt && !shift && (b'1' as u32..=b'9' as u32).contains(&vk) {
            let idx = (vk - b'1' as u32) as usize;
            let tabs = self.visible_tabs();
            if let Some(t) = tabs.get(idx) {
                self.set_tab(t.id);
            }
        }
    }

    pub fn handle_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        let Some(fid) = self.ui.focused_input.clone() else {
            return;
        };
        let changed = self
            .active_buffer_mut(&fid)
            .is_some_and(|b| b.insert_char(ch));
        if changed {
            self.ui.caret_blink_on = true;
            self.caret_blink_at = Instant::now();
            self.on_buffer_changed(&fid);
            self.needs_render = true;
        }
    }

    fn cycle_tab(&mut self, forward: bool) {
        let tabs = self.visible_tabs();
        if tabs.len() <= 1 {
            return;
        }
        let cur = tabs
            .iter()
            .position(|t| t.id == self.active_tab)
            .unwrap_or(0);
        let next = if forward {
            (cur + 1) % tabs.len()
        } else {
            (cur + tabs.len() - 1) % tabs.len()
        };
        self.set_tab(tabs[next].id);
    }

    fn active_buffer_mut(&mut self, id: &str) -> Option<&mut TextBuffer> {
        match id {
            "apps:q" => Some(&mut self.apps.query),
            "ask:draft" => Some(&mut self.ask.draft),
            "units:val" => Some(&mut self.convert.unit_input),
            "lp:title" => Some(&mut self.launchpad.f_title),
            "lp:target" => Some(&mut self.launchpad.f_target),
            "lp:group" => Some(&mut self.launchpad.f_group),
            "notes:body" => Some(&mut self.notes.buffer),
            "st:ask-url" => Some(&mut self.settings_ui.ask_base_url),
            "st:ask-mod" => Some(&mut self.settings_ui.ask_model),
            "st:dc-id" => Some(&mut self.settings_ui.discord_client_id),
            "timer:custom" => Some(&mut self.timer.custom_input),
            "todo:draft" => Some(&mut self.todos.draft),
            "vault:q" => Some(&mut self.vault.search),
            "vault:pin" => Some(&mut self.vault.pin_input),
            "vp:name" => Some(&mut self.vault.pw_name),
            "vp:user" => Some(&mut self.vault.pw_user),
            "vp:pass" => Some(&mut self.vault.pw_secret),
            "vt:name" => Some(&mut self.vault.totp_name),
            "vt:sec" => Some(&mut self.vault.totp_secret),
            "vt:acc" => Some(&mut self.vault.totp_account),
            "weather:q" => Some(&mut self.weather.query),
            other => other
                .strip_prefix("sec:")
                .map(|name| self.settings_ui.secret_buf.entry(name.to_string()).or_default()),
        }
    }

    fn on_buffer_changed(&mut self, id: &str) {
        match id {
            "notes:body" => {
                self.note_save_due = Some(Instant::now() + SAVE_DEBOUNCE);
            }
            "apps:q" => {
                self.apps.selected_idx = 0;
                self.apps.scroll_y = 0.0;
                self.update_shape_targets(false);
            }
            "weather:q" => {
                let q = self.weather.query.text.trim().to_string();
                if q.len() >= 2 {
                    self.weather.search_due_at = Some(Instant::now() + Duration::from_millis(280));
                } else {
                    self.weather.search_due_at = None;
                    self.weather.results.clear();
                }
            }
            "st:ask-url" => {
                let p = self.persisted.settings.ask.provider;
                self.persisted.settings.ask.config_mut(p).base_url =
                    self.settings_ui.ask_base_url.text.trim().to_string();
                self.save_persisted();
            }
            "st:ask-mod" => {
                let p = self.persisted.settings.ask.provider;
                self.persisted.settings.ask.config_mut(p).model =
                    self.settings_ui.ask_model.text.trim().to_string();
                self.save_persisted();
            }
            "lp:title" => {
                self.launchpad.f_suggestions_open = !self.launchpad.f_title.text.trim().is_empty();
                self.launchpad.f_error = None;
            }
            "lp:target" => {
                self.launchpad.f_error = None;
                self.launchpad.f_target_check_at = Some(Instant::now() + Duration::from_millis(250));
            }
            "vp:pass" => {
                self.vault.pw_generated = false;
            }
            "vault:pin" => {
                if self.vault.pin_input.text.len() == 4 {
                    self.submit_vault_pin();
                }
            }
            _ => {}
        }
    }

    // ---------- Tick & Periodic Scheduler ----------

    /// Advances animations and returns `true` if another 60fps animation frame is required.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut anim = false;
        self.ui.anim_time += dt;

        // Shape springs & fades
        anim |= self.shape_w.step(dt);
        anim |= self.shape_h.step(dt);
        anim |= self.shape_r.step(dt);
        anim |= self.shape_ear.step(dt);
        anim |= self.shadow_op.step(dt);
        anim |= self.open_op.step(dt);
        anim |= self.accent_tween.step(dt);
        self.media.accent_rgb = self.accent_tween.current;
        anim |= self.ui.step_animations(dt);

        if self.pin_shake.is_active() {
            self.pin_shake_offset = self.pin_shake.step(dt);
            anim = true;
        } else {
            self.pin_shake_offset = 0.0;
        }

        // Media lyric roll
        if self.media.lyric_roll_t < 1.0 {
            self.media.lyric_roll_t = (self.media.lyric_roll_t + dt / LYRICS_ROLL_DUR).min(1.0);
            anim = true;
        }

        // Audio EQ smoothing (and Discord speaking animation independent of music)
        let eq_active = self.media.eq_enabled
            && self.media.np.as_ref().is_some_and(|n| n.is_playing);
        let discord_speaking = self.snapshots.discord.call.as_ref().is_some_and(|c| c.speaking);
        if eq_active {
            let max_l = self.media.eq_levels.iter().copied().fold(0.0f32, f32::max);
            if max_l < 0.015 {
                self.media.eq_quiet += dt;
            } else {
                self.media.eq_quiet = 0.0;
            }
            for i in 0..4 {
                let target = if self.media.eq_quiet > 0.6 {
                    // Fallback subtle breathing bars when OS loopback reports silence
                    0.22 + 0.25 * (0.5 + 0.5 * (self.ui.anim_time * (2.6 + i as f32 * 0.7) + i as f32).sin())
                } else {
                    self.media.eq_levels[i].clamp(0.14, 1.0)
                };
                self.media.eq_values[i] += (target - self.media.eq_values[i]) * (dt * 16.0).min(1.0);
            }
            anim = true;
        } else if discord_speaking {
            for i in 0..4 {
                let target = 0.25 + 0.55 * (0.5 + 0.5 * (self.ui.anim_time * (5.0 + i as f32 * 1.1) + i as f32 * 1.4).sin());
                self.media.eq_values[i] += (target - self.media.eq_values[i]) * (dt * 16.0).min(1.0);
            }
            anim = true;
        }

        // Media title & live marquee scrolling
        if self.media.np.as_ref().is_some_and(|n| n.is_playing) {
            if self.status != NotchStatus::Open && self.live_activity_id() == Some("media") {
                self.media.marquee_offset = (self.media.marquee_offset + dt * 28.0) % 10_000.0;
                anim = true;
            } else if self.status == NotchStatus::Open && self.active_tab == "media" {
                self.media.title_marquee_offset = (self.media.title_marquee_offset + dt * 28.0) % 10_000.0;
                anim = true;
            }
        }

        // Continuous animation states
        if self.status == NotchStatus::Open && self.active_tab == "media" && self.media.np.as_ref().is_some_and(|n| n.is_playing) {
            anim = true;
        }
        if self.status == NotchStatus::Open && self.active_tab == "timer" && self.persisted.timer.ends_at.is_some() {
            anim = true;
        }
        if self.status == NotchStatus::Open && self.active_tab == "ask" && self.ask.streaming_id.is_some() {
            anim = true;
        }
        if self.status == NotchStatus::Open && (self.trading.loading || self.usage.loading || self.convert.busy) {
            anim = true;
        }
        if self.snapshots.discord.call.as_ref().is_some_and(|c| c.speaking) {
            anim = true;
        }
        if self
            .tooltip_state
            .as_ref()
            .is_some_and(|t| t.since.elapsed() < Duration::from_millis(560))
        {
            anim = true;
        }

        self.refresh_hit_rect();
        self.sync_hit_test();
        if anim {
            self.needs_render = true;
        }
        anim
    }

    /// Runs every ~100ms by Win32 timer (never spins CPU when idle).
    pub fn periodic_tick(&mut self) {
        let now = Instant::now();

        // Safety net: if a drag/slider capture survived a dropped WM_LBUTTONUP (e.g., over an
        // elevated window or focus race), release it once the primary button is no longer held.
        if self.has_pointer_capture() && !primary_mouse_button_down() {
            if let Some(hwnd) = self.ctx.hwnd() {
                unsafe {
                    if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    }
                }
            }
            self.cancel_active_drags();
        }

        // Delayed hover open / leave close
        if let Some(due) = self.hover_open_due {
            if now >= due {
                self.hover_open_due = None;
                self.open_notch(None, false, false);
            }
        }
        if let Some(due) = self.leave_close_due {
            if now >= due {
                self.leave_close_due = None;
                if self.may_auto_close() {
                    self.close_notch(false);
                }
            }
        }

        // Debounced note save
        if let Some(due) = self.note_save_due {
            if now >= due {
                self.note_save_due = None;
                self.persisted.note = self.notes.buffer.text.clone();
                self.save_persisted();
                self.notes.saved_until = Some(now + Duration::from_secs(2));
                self.needs_render = true;
            }
        }

        // Caret blink
        if self.ui.focused_input.is_some() && now.duration_since(self.caret_blink_at) >= Duration::from_millis(530) {
            self.caret_blink_at = now;
            self.ui.caret_blink_on = !self.ui.caret_blink_on;
            self.needs_render = true;
        }

        // Debounced weather search
        if let Some(due) = self.weather.search_due_at {
            if now >= due {
                self.weather.search_due_at = None;
                let q = self.weather.query.text.trim().to_string();
                self.search_weather_places(q);
            }
        }

        // Debounced launchpad target validation
        if let Some(due) = self.launchpad.f_target_check_at {
            if now >= due {
                self.launchpad.f_target_check_at = None;
                let t = self.launchpad.f_target.text.trim().to_string();
                if t.is_empty() {
                    self.launchpad.f_target_status = "idle".into();
                } else {
                    self.launchpad.f_target_status = if apps::check_launchpad_target(t) {
                        "valid".into()
                    } else {
                        "missing".into()
                    };
                }
                self.needs_render = true;
            }
        }

        // Minute clock repaint
        let hm = format::local_hm();
        if hm != self.last_minute {
            self.last_minute = hm;
            self.needs_render = true;
        }

        // Timer expiration & alarm trigger
        self.sync_timer_state();

        // Artwork hold expiry
        if self.media.art_hold_until.is_some_and(|u| now >= u) {
            self.media.art_hold_until = None;
            self.media.held_artwork = None;
            self.needs_render = true;
        }

        // Active lyric line update
        if self.status == NotchStatus::Open && self.active_tab == "media" && self.persisted.settings.show_lyrics {
            self.update_active_lyric_line();
        }

        // Privacy dots poll (every 1.5s if enabled or presentation auto enabled)
        if (self.persisted.settings.privacy_dots || self.persisted.settings.presentation.auto)
            && now.duration_since(self.last_privacy_poll) >= Duration::from_millis(1500)
        {
            self.last_privacy_poll = now;
            let ctx = self.ctx.clone();
            self.ctx.spawn_async(async move {
                let p = tokio::task::spawn_blocking(privacy::privacy_state)
                    .await
                    .unwrap_or(privacy::Privacy { mic: false, camera: false, screen: false });
                ctx.dispatch(move |app| {
                    if p.mic != app.system.privacy.mic
                        || p.camera != app.system.privacy.camera
                        || p.screen != app.system.privacy.screen
                    {
                        if !p.screen {
                            app.system.privacy_snoozed = false;
                        }
                        app.system.privacy = p;
                        app.needs_render = true;
                    }
                });
            });
        }

        // Live system volume poll (every 200ms while Overview or Media mixer is visible)
        if should_poll_volume(
            self.status == NotchStatus::Open,
            &self.active_tab,
            self.media.mixer_open,
            self.overview.dragging_vol,
            self.active_slider.is_some(),
            now,
            self.last_controls_poll,
            self.volume_in_flight,
        ) {
            self.poll_volume();
        }

        // System stats poll (1s when open/gaming live, 3s when enabled in background)
        let sys_fast = (self.status == NotchStatus::Open && self.active_tab == "system") || self.gaming_live();
        let sys_enabled = self.persisted.settings.tool_enabled("system")
            || self.persisted.settings.gaming.mode != GamingMode::Off;
        if sys_fast && now.duration_since(self.last_sys_poll) >= Duration::from_secs(1) {
            self.last_sys_poll = now;
            self.poll_system(true);
        } else if !sys_fast && sys_enabled && now.duration_since(self.last_sys_poll) >= Duration::from_secs(3) {
            self.last_sys_poll = now;
            self.poll_system(false);
        }

        // FPS poll while gaming live
        if self.gaming_live() && now.duration_since(self.last_fps_poll) >= Duration::from_secs(1) {
            self.last_fps_poll = now;
            let ctx = self.ctx.clone();
            self.ctx.spawn_async(async move {
                let f = tokio::task::spawn_blocking(fps::gaming_fps).await.ok();
                ctx.dispatch(move |app| {
                    if let Some(f) = f {
                        app.system.fps = f.fps;
                        app.system.fps_error = f.error.map(String::from);
                        app.needs_render = true;
                    }
                });
            });
        }

        // Mixer refresh while open (1.5s, matching main, off UI thread with timeout fallback)
        if let Some(since) = self.media.mixer_in_flight_since {
            if now.duration_since(since) >= MIXER_TIMEOUT && !self.media.mixer_timed_out {
                self.media.mixer_timed_out = true;
                self.media.mixer_loading = false;
                self.needs_render = true;
            }
        }
        if self.active_slider.is_none()
            && should_poll_mixer(
                self.status == NotchStatus::Open && self.media.mixer_open,
                self.active_tab == "media",
                now,
                self.last_mixer_poll,
                self.media.mixer_in_flight_since,
                MIXER_POLL_INTERVAL,
            )
        {
            self.poll_mixer();
        }

        // Vault TOTP live code refresh & PIN lockout countdown & revealed secret expiry
        if self.status == NotchStatus::Open && self.active_tab == "vault" {
            let now_i = now;
            let prev_len = self.vault.revealed.len();
            self.vault.revealed.retain(|_, (_, until)| *until > now_i);
            if self.vault.revealed.len() != prev_len {
                self.needs_render = true;
            }
            if self.vault.pin_wait_secs > 0 {
                if self.vault.pin_tick_at.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1)) {
                    self.vault.pin_tick_at = Some(now);
                    self.vault.pin_wait_secs = self.vault.pin_wait_secs.saturating_sub(1);
                    self.needs_render = true;
                }
            }
            if self.vault.totp_tab
                && self.vault.status.as_ref().is_some_and(|s| s.has_pin && !s.unreadable)
                && self.vault.next_codes_at.is_none_or(|t| now >= t)
            {
                self.refresh_vault_codes();
            }
        }

        // Clear short flashes
        if self.tooltip_state.as_ref().is_some_and(|t| {
            self.status == NotchStatus::Open
                && !self.persisted.focus_mode
                && now.duration_since(t.since).as_millis() >= 520
        }) {
            self.needs_render = true;
        } else if self.tooltip_state.is_some()
            && (self.status != NotchStatus::Open || self.persisted.focus_mode)
        {
            self.tooltip_state = None;
            self.last_hovered_id = None;
            self.ui.hovered_id = None;
            self.needs_render = true;
        }
        if self.settings_ui.alarm_preview_until.is_some_and(|u| now >= u && !audio_alarm::alarm_ringing()) {
            self.settings_ui.alarm_preview_until = None;
            self.needs_render = true;
        }
    }

    fn sync_timer_state(&mut self) {
        if let Some(ends) = self.persisted.timer.ends_at {
            let now = now_ms();
            if now >= ends {
                self.persisted.timer.ends_at = None;
                self.persisted.timer.remaining = 0.0;
                self.persisted.timer.finished = true;
                self.timer.ringing = true;
                let a = &self.persisted.settings.alarm;
                audio_alarm::play_alarm(a.sound, a.volume, a.duration);
                self.save_persisted();
                if self.persisted.focus_mode {
                    self.persisted.focus_mode = false;
                    self.save_persisted();
                    self.sync_hit_test();
                }
                self.open_notch(Some("timer"), false, false);
            } else {
                let sec = ((ends - now) / 1000) as i64;
                if sec != self.last_timer_sec {
                    self.last_timer_sec = sec;
                    self.needs_render = true;
                }
            }
        } else if self.timer.ringing && !audio_alarm::alarm_ringing() {
            self.timer.ringing = false;
            self.needs_render = true;
        }
    }

    // ---------- Helpers & Backend Calls ----------

    pub fn has_pointer_capture(&self) -> bool {
        self.dragging_window
            || self.active_slider.is_some()
            || self.lp_drag_pending.is_some()
            || self.settings_ui.tool_drag_id.is_some()
            || self.ui.pressed_id.is_some()
    }

    pub fn cancel_active_drags(&mut self) {
        let mut changed = self.ui.pressed_id.take().is_some();
        if self.dragging_window {
            self.dragging_window = false;
            self.win_drag_start_cursor = None;
            changed = true;
        }
        if self.active_slider.take().is_some() {
            self.media.scrubbing = false;
            self.overview.dragging_vol = false;
            changed = true;
        }
        if let Some(d) = self.lp_drag_pending.take() {
            let mut restored = Vec::new();
            for id in d.orig_ids {
                if let Some(e) = self.persisted.launchpad.iter().find(|x| x.id == id).cloned() {
                    restored.push(e);
                }
            }
            if !restored.is_empty() {
                self.persisted.launchpad = restored;
            }
            self.launchpad.drag = None;
            changed = true;
        }
        if self.settings_ui.tool_drag_id.take().is_some() {
            if !self.tool_drag_orig.is_empty() {
                self.persisted.settings.tools = std::mem::take(&mut self.tool_drag_orig);
            }
            self.settings_ui.tool_drag_moved = false;
            changed = true;
        }
        if changed {
            self.sync_hit_test();
            self.schedule_leave_if_needed();
            self.needs_render = true;
        }
    }

    fn apply_slider(&mut self, target: SliderTarget, val: f32, commit: bool) {
        match target {
            SliderTarget::MasterVolume => {
                self.overview.dragging_vol = true;
                let lvl = clamp_unit_level(val);
                if let Some(v) = self.overview.volume.as_mut() {
                    v.level = lvl;
                }
                if let Some(v) = self.media.system_vol.as_mut() {
                    v.level = lvl;
                }
                self.handle_action(Action::SetMasterVolume(lvl));
            }
            SliderTarget::MixerApp(id) => {
                self.handle_action(Action::MixerSetLevel(id, val));
            }
            SliderTarget::MediaSeek => {
                let dur = self.media.np.as_ref().map(|n| n.duration).unwrap_or(0.0);
                let ratio = clamp_unit_level(val);
                self.media.scrubbing = !commit;
                self.media.scrub_ratio = ratio;
                if commit {
                    let secs = seek_seconds_from_slider(ratio, dur);
                    self.handle_action(Action::MediaSeek(secs as f32));
                }
            }
            SliderTarget::ConvertQuality => self.convert.quality = val.clamp(10.0, 100.0),
            SliderTarget::VaultGenLen => {
                self.persisted.vault_generator.length = (val.round() as usize).clamp(8, 64);
                if commit {
                    self.save_persisted();
                }
            }
            SliderTarget::AlarmVolume => {
                self.persisted.settings.alarm.volume = (val / 100.0).clamp(0.05, 1.0);
                if commit {
                    self.save_persisted();
                }
            }
        }
    }

    fn media_cmd(&mut self, action: &str, position: Option<f64>) {
        let ctx = self.ctx.clone();
        let act = action.to_string();
        self.ctx.spawn_async(async move {
            let _ = media::media_control(ctx, act, position).await;
        });
    }

    fn update_media_accent(&mut self) {
        let art = self
            .media
            .np
            .as_ref()
            .and_then(|n| n.artwork.as_deref())
            .or(self.media.held_artwork.as_deref());
        let rgb = self.accent_cache.from_data_url(art);
        self.accent_tween.set_target(rgb, 0.5);
    }

    fn maybe_fetch_lyrics(&mut self) {
        if !self.persisted.settings.show_lyrics {
            return;
        }
        let Some(np) = self.media.np.clone() else {
            self.media.lyrics = None;
            return;
        };
        let key = format!("{}|{}", np.title, np.artist);
        if key == self.media.lyrics_key {
            return;
        }
        self.media.lyrics_key = key.clone();
        self.media.lyrics = None;
        self.media.lyric_active_idx = -1;
        self.media.lyrics_gen += 1;
        let gen = self.media.lyrics_gen;
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = lyrics::lyrics_get(np.title, np.artist, np.duration, &ctx.lyrics).await;
            ctx.dispatch(move |app| {
                if app.media.lyrics_gen == gen && app.media.lyrics_key == key {
                    app.media.lyrics = res.ok().flatten();
                    app.update_active_lyric_line();
                    app.needs_render = true;
                }
            });
        });
    }

    fn update_active_lyric_line(&mut self) {
        let Some(lines) = &self.media.lyrics else { return };
        let pos = self.media.live_position();
        let mut idx: isize = -1;
        for (i, line) in lines.iter().enumerate() {
            if line.time <= pos + 0.12 {
                idx = i as isize;
            } else {
                break;
            }
        }
        if idx != self.media.lyric_active_idx {
            if self.media.lyric_active_idx >= 0 {
                if let Some(prev) = lines.get(self.media.lyric_active_idx as usize) {
                    self.media.lyric_prev_text = prev.text.clone();
                }
            }
            self.media.lyric_active_idx = idx;
            self.media.lyric_roll_t = 0.0;
            self.media.lyric_line_started_at = Instant::now();
            self.needs_render = true;
        }
    }

    fn poll_controls(&mut self) {
        self.last_controls_poll = Instant::now();
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let vol = controls::volume_get().await.ok();
            let foc = controls::focus_get().await;
            ctx.dispatch(move |app| {
                let mut dirty = false;
                if !app.overview.dragging_vol {
                    if let Some(v) = vol {
                        let changed = app.overview.volume.as_ref().is_none_or(|old| {
                            (old.level - v.level).abs() >= 0.004 || old.muted != v.muted
                        });
                        if changed {
                            app.overview.volume = Some(v.clone());
                            app.media.system_vol = Some(v);
                            dirty = true;
                        }
                    }
                }
                let foc_changed = app.overview.focus.as_ref().is_none_or(|old| {
                    old.active != foc.active || old.kind != foc.kind
                });
                if foc_changed {
                    app.overview.focus = Some(foc);
                    dirty = true;
                }
                if dirty {
                    app.needs_render = true;
                }
            });
        });
    }

    fn poll_volume(&mut self) {
        self.last_controls_poll = Instant::now();
        self.volume_in_flight = true;
        controls::request_volume_get(&self.ctx);
    }

    pub fn apply_volume_result(&mut self, vol: Option<controls::Volume>, from_set: bool) {
        if !from_set {
            self.volume_in_flight = false;
        }
        let Some(v) = vol else { return };
        if !from_set && (self.overview.dragging_vol || self.active_slider.is_some()) {
            return;
        }
        let changed = self.overview.volume.as_ref().is_none_or(|old| {
            (old.level - v.level).abs() >= 0.004 || old.muted != v.muted
        });
        if changed || from_set {
            self.overview.volume = Some(v.clone());
            self.media.system_vol = Some(v);
            if changed {
                self.needs_render = true;
            }
        }
    }

    fn poll_mixer(&mut self) {
        if self.media.mixer_in_flight_since.is_some() {
            return;
        }
        self.last_mixer_poll = Instant::now();
        self.media.mixer_req_gen = self.media.mixer_req_gen.wrapping_add(1);
        let req_id = self.media.mixer_req_gen;
        let playing = self.ctx.media.shown().map(|(id, _)| id).unwrap_or_default();
        self.media.mixer_in_flight_since = Some(self.last_mixer_poll);
        if self.media.mixer_apps.is_empty() {
            self.media.mixer_loading = true;
        }
        crate::perf::log_tid(&format!("APP poll_mixer dispatch req={req_id}"));
        if !mixer::request_list(&self.ctx, req_id, playing) {
            self.media.mixer_in_flight_since = None;
            self.media.mixer_loading = false;
            self.media.mixer_timed_out = true;
            self.needs_render = true;
        }
    }

    pub fn apply_mixer_result(
        &mut self,
        req_id: u64,
        result: Result<Vec<mixer::AppVolume>, String>,
    ) {
        self.media.mixer_in_flight_since = None;
        let was_loading = self.media.mixer_loading;
        let was_timed_out = self.media.mixer_timed_out;
        self.media.mixer_loading = false;
        if !should_accept_mixer_result(self.media.mixer_open, req_id, self.media.mixer_req_gen) {
            if was_loading || was_timed_out {
                self.media.mixer_timed_out = false;
                self.needs_render = true;
            }
            return;
        }
        match result {
            Ok(list) => {
                crate::perf::log_tid(&format!("APP poll_mixer apply req={req_id} len={}", list.len()));
                self.media.mixer_timed_out = false;
                let changed = mixer_rows_changed(&self.media.mixer_apps, &list);
                let prev_len = self.media.mixer_apps.len();
                if changed {
                    self.media.mixer_apps = list;
                    if self.media.mixer_open && self.media.mixer_apps.len() != prev_len {
                        self.update_shape_targets(false);
                    }
                    self.needs_render = true;
                } else if was_loading || was_timed_out {
                    self.needs_render = true;
                }
            }
            Err(_) => {
                self.media.mixer_timed_out = true;
                self.needs_render = true;
            }
        }
    }

    fn poll_system(&mut self, full: bool) {
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let c = ctx.clone();
            let st = tokio::task::spawn_blocking(move || system::system_stats(full, &c.system))
                .await
                .ok();
            if let Some(st) = st {
                ctx.dispatch(move |app| {
                    app.push_system_stats(st);
                });
            }
        });
    }

    pub fn push_system_stats(&mut self, st: system::Stats) {
        fn push_cap(v: &mut Vec<f32>, val: f32) {
            v.push(val);
            if v.len() > 60 {
                v.remove(0);
            }
        }
        push_cap(&mut self.system.hist_cpu, st.cpu as f32);
        let mem_pct = if st.mem_total > 0 {
            (st.mem_used as f64 / st.mem_total as f64 * 100.0) as f32
        } else {
            0.0
        };
        push_cap(&mut self.system.hist_mem, mem_pct);
        push_cap(
            &mut self.system.hist_gpu,
            st.gpu.map(|v| v as f32).unwrap_or(f32::NAN),
        );
        push_cap(
            &mut self.system.hist_ping,
            st.ping.map(|v| v as f32).unwrap_or(f32::NAN),
        );
        self.system.stats = Some(st);
        self.system.last_stats_at = Some(Instant::now());
        self.system.tick += 1;
        if self.gaming_live() {
            self.update_shape_targets(false);
        }
        self.needs_render = true;
    }

    fn refresh_monitors(&mut self) {
        self.settings_ui.monitors = display::display_monitors();
    }

    fn ingest_paths(&mut self, paths: Vec<String>) {
        if self.active_tab == "shelf" {
            let probe = convert::convert_probe(paths);
            for f in probe.files {
                if !self.persisted.shelf.iter().any(|s| s.path == f.path) {
                    self.persisted.shelf.insert(
                        0,
                        ShelfItem {
                            path: f.path,
                            name: f.name,
                            kind: f.kind.to_string(),
                            ext: f.ext,
                            size: f.size,
                            added_at: now_ms(),
                        },
                    );
                }
            }
            self.save_persisted();
            self.ensure_shelf_previews();
        } else if self.active_tab == "convert" {
            self.convert.units_mode = false;
            self.convert.results = None;
            let probe = convert::convert_probe(paths);
            self.convert.ffmpeg = probe.ffmpeg;
            for f in probe.files {
                if !self.convert.files.iter().any(|x| x.path == f.path) {
                    self.convert.files.push(f);
                }
            }
            if let Some(kind) = crate::views::convert::common_kind(&self.convert.files) {
                let first_ext = self.convert.files[0].ext.clone();
                let targets = crate::views::convert::targets_for(kind);
                if self.convert.target.is_none()
                    || !targets.contains(&self.convert.target.as_deref().unwrap_or(""))
                {
                    self.convert.target = targets
                        .iter()
                        .copied()
                        .find(|t| !crate::views::convert::same_format(&first_ext, t))
                        .or_else(|| targets.first().copied())
                        .map(String::from);
                }
            }
        }
        self.needs_render = true;
    }

    fn paste_files_into_active_tool(&mut self) {
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = clipboard::clipboard_paste_files().await;
            ctx.dispatch(move |app| {
                match res {
                    Ok(paths) if !paths.is_empty() => app.ingest_paths(paths),
                    _ => {
                        let until = Some(Instant::now() + Duration::from_millis(1600));
                        if app.active_tab == "shelf" {
                            app.shelf.nothing_flash_until = until;
                        } else {
                            app.convert.nothing_flash_until = until;
                        }
                    }
                }
                app.needs_render = true;
            });
        });
    }

    fn open_unit_select(&mut self, is_from: bool) {
        let defs = crate::views::convert::unit_defs(&self.convert.unit_cat);
        let cur = if is_from {
            self.convert.unit_from.as_str()
        } else {
            self.convert.unit_to.as_str()
        };
        let opts = defs
            .iter()
            .map(|&(id, lbl, _)| SelectOption {
                label: lbl.to_string(),
                action: if is_from {
                    Action::UnitPickFrom(id.into())
                } else {
                    Action::UnitPickTo(id.into())
                },
                selected: id == cur,
                icon: None,
            })
            .collect();
        let trig_id = if is_from { "un:from" } else { "un:to" };
        let anchor = self
            .ui
            .hits
            .iter()
            .rev()
            .find(|z| z.id == trig_id)
            .map(|z| z.rect)
            .unwrap_or_else(|| {
                if is_from {
                    Rect::new(150.0, 200.0, 140.0, 28.0)
                } else {
                    Rect::new(360.0, 200.0, 140.0, 28.0)
                }
            });
        self.select_popup = Some(SelectPopup {
            id: if is_from { "u:from" } else { "u:to" }.into(),
            anchor,
            options: opts,
            scroll: 0.0,
        });
    }

    // ---------- Apps & Launchpad ----------

    pub fn merged_apps(&self) -> Vec<MergedApp> {
        let mut out: Vec<MergedApp> = self
            .apps
            .indexed
            .iter()
            .map(|a| MergedApp {
                id: a.id.clone(),
                name: a.name.clone(),
                target_path: a.target_path.clone(),
                lnk_path: a.lnk_path.clone(),
                kind: if a.lnk_path.is_empty() { "exe".into() } else { "lnk".into() },
                is_added: false,
                available: true,
            })
            .collect();
        for added in &self.persisted.apps_added {
            if !out.iter().any(|x| x.id == added.id) {
                out.push(MergedApp {
                    id: added.id.clone(),
                    name: added.name.clone(),
                    target_path: added.target_path.clone(),
                    lnk_path: added.lnk_path.clone(),
                    kind: added.kind.clone(),
                    is_added: true,
                    available: !self.apps.unavailable_ids.contains(&added.id),
                });
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }

    pub fn apps_sections(&self) -> (Vec<(Option<&'static str>, Vec<MergedApp>)>, Vec<MergedApp>) {
        let all_apps = self.merged_apps();
        let q = self.apps.query.text.trim();
        if !q.is_empty() {
            let mut scored: Vec<(i32, MergedApp)> = all_apps
                .into_iter()
                .filter_map(|a| {
                    let sc = score_app(&a.name, q);
                    (sc > 0).then_some((sc, a))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
            let rows: Vec<MergedApp> = scored
                .into_iter()
                .take(crate::views::apps::MAX_RESULTS)
                .map(|(_, a)| a)
                .collect();
            return (vec![(None, rows.clone())], rows);
        }

        let pinned_set: HashSet<&str> = self.persisted.apps_pinned.iter().map(|s| s.as_str()).collect();
        let pinned: Vec<MergedApp> = all_apps
            .iter()
            .filter(|a| pinned_set.contains(a.id.as_str()))
            .cloned()
            .collect();
        let mut recent: Vec<MergedApp> = Vec::new();
        for rid in &self.persisted.apps_recent {
            if !pinned_set.contains(rid.as_str()) {
                if let Some(a) = all_apps.iter().find(|x| &x.id == rid) {
                    recent.push(a.clone());
                }
            }
        }
        let recent_ids: Vec<String> = recent.iter().map(|a| a.id.clone()).collect();
        let mut sections = Vec::new();
        let mut flat = Vec::new();
        if !pinned.is_empty() {
            flat.extend(pinned.clone());
            sections.push((Some("Pinned"), pinned));
        }
        if !recent.is_empty() {
            flat.extend(recent.clone());
            sections.push((Some("Recent"), recent));
        }
        let rest: Vec<MergedApp> = all_apps
            .into_iter()
            .filter(|a| !pinned_set.contains(a.id.as_str()) && !recent_ids.contains(&a.id))
            .collect();
        if !rest.is_empty() {
            let hdr = if sections.is_empty() { None } else { Some("All apps") };
            flat.extend(rest.clone());
            sections.push((hdr, rest));
        }
        (sections, flat)
    }

    pub fn ensure_shelf_previews(&mut self) {
        let paths: Vec<String> = self
            .persisted
            .shelf
            .iter()
            .filter(|s| s.kind == "image")
            .map(|s| s.path.clone())
            .collect();
        for p in paths {
            if self.shelf.previews.contains_key(&p) || self.shelf.preview_loading.contains(&p) {
                continue;
            }
            self.shelf.preview_loading.insert(p.clone());
            let p_c = p.clone();
            let ctx = self.ctx.clone();
            self.ctx.spawn_async(async move {
                let res = convert::file_preview(p_c.clone()).await;
                ctx.dispatch(move |app| {
                    app.shelf.preview_loading.remove(&p_c);
                    app.shelf.previews.insert(p_c, res);
                    app.needs_render = true;
                });
            });
        }
    }

    pub fn ensure_app_icons(&mut self, ids: &[String]) {
        for id in ids {
            if self.apps.icons.contains_key(id) || self.apps.icon_in_flight.contains(id) {
                continue;
            }
            self.apps.icon_in_flight.insert(id.clone());
            let id_c = id.clone();
            let ctx = self.ctx.clone();
            self.ctx.spawn_async(async move {
                let res = apps::get_app_icon(id_c.clone(), ctx.clone()).await.ok().flatten();
                ctx.dispatch(move |app| {
                    app.apps.icon_in_flight.remove(&id_c);
                    app.apps.icons.insert(id_c, res);
                    app.needs_render = true;
                });
            });
        }
    }

    fn refresh_apps_list(&mut self) {
        if self.apps.last_refresh_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return;
        }
        self.apps.last_refresh_at = Some(Instant::now());
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            if let Ok(list) = apps::refresh_apps(ctx.clone()).await {
                ctx.dispatch(move |app| {
                    app.apps.indexed = list;
                    app.update_shape_targets(false);
                    app.needs_render = true;
                });
            }
        });
    }

    fn sync_added_apps_backend(&mut self) {
        let entries: Vec<apps::AppEntry> = self
            .persisted
            .apps_added
            .iter()
            .map(|a| apps::AppEntry {
                id: a.id.clone(),
                name: a.name.clone(),
                target_path: a.target_path.clone(),
                lnk_path: a.lnk_path.clone(),
            })
            .collect();
        let bad = apps::sync_added_apps(entries, &self.ctx.apps);
        self.apps.unavailable_ids = bad.into_iter().collect();
    }

    fn reorder_launchpad_drag(&mut self, drag: &mut LpDragState) {
        let Some(grid) = self
            .ui
            .scrolls
            .iter()
            .rev()
            .find(|z| z.id == "lp-grid")
            .map(|z| z.rect)
        else {
            return;
        };
        if let Some(target_idx) = crate::views::launchpad::grid_slot_at(
            grid,
            self.launchpad.scroll_y,
            drag.draft_ids.len(),
            drag.cur_x,
            drag.cur_y,
        ) {
            let _ = crate::views::launchpad::move_id_to_index(
                &mut drag.draft_ids,
                &drag.id,
                target_idx,
            );
        }
    }

    // ---------- Trading / Usage / Weather ----------

    fn fetch_trading(&mut self, force: bool) {
        if self.trading.loading {
            return;
        }
        if !force && self.trading.data.is_some() && self.last_trading_poll.elapsed() < Duration::from_secs(60) {
            return;
        }
        self.trading.loading = true;
        self.trading.error = None;
        self.last_trading_poll = Instant::now();
        let env = self.persisted.settings.trading.env.as_str().to_string();
        let today = format::local_today_iso();
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = trading::trading_fetch(env, today, ctx.clone()).await;
            ctx.dispatch(move |app| {
                app.trading.loading = false;
                match res {
                    Ok(data) => {
                        app.trading.data = Some(data);
                        app.trading.error = None;
                        app.trading.updated_at_ms = Some(now_ms());
                    }
                    Err(e) => {
                        app.trading.error = Some(e);
                    }
                }
                app.needs_render = true;
            });
        });
    }

    fn fetch_usage(&mut self, force: bool) {
        if self.usage.loading {
            return;
        }
        if !force && !self.usage.providers.is_empty() && self.last_usage_poll.elapsed() < Duration::from_secs(120) {
            return;
        }
        let u = &self.persisted.settings.usage;
        let mut wanted = Vec::new();
        if u.claude { wanted.push("claude".into()); }
        if u.codex { wanted.push("codex".into()); }
        if u.gemini { wanted.push("gemini".into()); }
        if u.cursor { wanted.push("cursor".into()); }
        if wanted.is_empty() {
            self.usage.providers.clear();
            return;
        }
        self.usage.loading = true;
        self.last_usage_poll = Instant::now();
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = usage::usage_fetch(wanted, ctx.clone()).await;
            ctx.dispatch(move |app| {
                app.usage.loading = false;
                if let Ok(list) = res {
                    app.usage.providers = list;
                }
                app.needs_render = true;
            });
        });
    }

    fn fetch_weather_if_needed(&mut self, force: bool) {
        let Some(place) = self.persisted.settings.weather.clone() else { return };
        let key = format!("{},{}", place.lat, place.lon);
        if !force
            && self.weather.forecast_key == key
            && self.weather.forecast.is_some()
            && self.weather.forecast_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600))
        {
            return;
        }
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
                &current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day\
                &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=7",
                place.lat, place.lon
            );
            let res = fetch_forecast_json(&url).await;
            ctx.dispatch(move |app| {
                match res {
                    Ok(fc) => {
                        app.weather.forecast = Some(fc);
                        app.weather.forecast_key = key;
                        app.weather.forecast_at = Some(Instant::now());
                        app.weather.error = false;
                    }
                    Err(_) => {
                        app.weather.error = true;
                    }
                }
                app.needs_render = true;
            });
        });
    }

    fn detect_weather_ip(&mut self, force: bool) {
        if self.weather.locating || (!force && self.weather_detect_started) {
            return;
        }
        self.weather_detect_started = true;
        self.weather.locating = true;
        self.weather.detect_failed = false;
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = fetch_ip_place().await;
            ctx.dispatch(move |app| {
                app.weather.locating = false;
                if let Some((name, lat, lon)) = res {
                    let can_apply = force
                        || app.persisted.settings.weather.is_none()
                        || app.persisted.settings.weather.as_ref().is_some_and(|w| w.auto);
                    if can_apply {
                        app.persisted.settings.weather = Some(WeatherPlace {
                            name,
                            lat,
                            lon,
                            auto: true,
                        });
                        app.save_persisted();
                        app.fetch_weather_if_needed(true);
                    }
                } else {
                    app.weather.detect_failed = app.persisted.settings.weather.is_none();
                }
                app.needs_render = true;
            });
        });
    }

    fn search_weather_places(&mut self, q: String) {
        if q.len() < 2 {
            return;
        }
        self.weather.search_gen += 1;
        let gen = self.weather.search_gen;
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = fetch_geocode(&q).await.unwrap_or_default();
            ctx.dispatch(move |app| {
                if app.weather.search_gen == gen {
                    app.weather.results = res;
                    app.needs_render = true;
                }
            });
        });
    }

    // ---------- Vault ----------

    fn refresh_vault_status(&mut self, fetch_codes: bool) {
        let st = vault::vault_status(&self.ctx);
        let need_codes = fetch_codes && st.has_pin && !st.unreadable;
        self.vault.status = Some(st);
        if need_codes {
            self.refresh_vault_codes();
        }
        self.needs_render = true;
    }

    fn check_vault_hello_supported(&mut self) {
        if self.last_vault_hello_check {
            return;
        }
        self.last_vault_hello_check = true;
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let sup = vault::vault_hello_supported().await;
            ctx.dispatch(move |app| {
                app.vault.hello_supported = sup;
                app.needs_render = true;
            });
        });
    }

    fn refresh_vault_codes(&mut self) {
        if let Ok(codes) = vault::vault_codes(&self.ctx) {
            let mut map = std::collections::HashMap::new();
            let mut next_wait = 30u64;
            for c in codes {
                next_wait = next_wait.min(c.remaining.max(1));
                map.insert(c.id.clone(), c);
            }
            self.vault.codes = map;
            self.vault.next_codes_at = Some(Instant::now() + Duration::from_secs(next_wait.min(5)));
        }
    }

    fn begin_vault_unlock(&mut self, retry: Option<VaultRetry>) {
        self.vault.pending_retry = retry;
        if self.active_tab == "settings" {
            self.set_tab("vault");
        }
        let hello = self.vault.status.as_ref().is_some_and(|s| s.hello);
        if hello {
            self.vault.screen = VaultScreen::Hello;
            self.vault.hello_error = None;
            self.trigger_hello_unlock();
        } else {
            self.vault.screen = VaultScreen::Pin;
            self.vault.pin_input.clear();
            self.vault.pin_error = None;
            self.focus_input(Some("vault:pin".into()));
        }
    }

    fn trigger_hello_unlock(&mut self) {
        if self.vault.hello_waiting {
            return;
        }
        self.vault.hello_waiting = true;
        self.vault.hello_error = None;
        let ctx = self.ctx.clone();
        self.ctx.spawn_async(async move {
            let res = vault::vault_hello_unlock(ctx.clone()).await;
            ctx.dispatch(move |app| {
                app.vault.hello_waiting = false;
                match res {
                    Ok(()) => {
                        app.refresh_vault_status(true);
                        app.vault.screen = VaultScreen::List;
                        app.run_vault_retry();
                    }
                    Err(e) => {
                        app.vault.hello_error = Some(crate::views::vault::vault_error_text(&e).to_string());
                    }
                }
                app.needs_render = true;
            });
        });
    }

    fn submit_vault_pin(&mut self) {
        let pin = self.vault.pin_input.text.clone();
        self.vault.pin_input.clear();

        // Inline settings PIN change flow
        if let Some(step) = self.vault.settings_pin_step {
            match step {
                VaultSettingsPinStep::Unlock => {
                    match vault::vault_unlock(pin, &self.ctx) {
                        Ok(()) => {
                            self.vault.pin_error = None;
                            self.vault.settings_pin_step = Some(VaultSettingsPinStep::NewPin);
                            self.refresh_vault_status(false);
                        }
                        Err(e) => self.handle_pin_err(e),
                    }
                }
                VaultSettingsPinStep::NewPin => {
                    self.vault.settings_pin_first = pin;
                    self.vault.settings_pin_step = Some(VaultSettingsPinStep::ConfirmPin);
                    self.vault.pin_error = None;
                }
                VaultSettingsPinStep::ConfirmPin => {
                    if pin == self.vault.settings_pin_first {
                        match vault::vault_change_pin(pin, &self.ctx) {
                            Ok(()) => {
                                self.vault.settings_pin_step = None;
                                self.vault.settings_pin_notice = Some("PIN updated".into());
                                self.focus_input(None);
                            }
                            Err(e) => self.handle_pin_err(e),
                        }
                    } else {
                        self.vault.pin_error = Some("PINs didn't match".into());
                        self.pin_shake.trigger();
                        self.vault.settings_pin_step = Some(VaultSettingsPinStep::NewPin);
                    }
                }
            }
            return;
        }

        match self.vault.screen {
            VaultScreen::Setup1 => {
                self.vault.pin_setup_first = pin;
                self.vault.pin_error = None;
                self.vault.screen = VaultScreen::Setup2;
            }
            VaultScreen::Setup2 => {
                if pin == self.vault.pin_setup_first {
                    match vault::vault_setup(pin, &self.ctx) {
                        Ok(()) => {
                            self.vault.screen = VaultScreen::List;
                            self.vault.pin_error = None;
                            self.focus_input(None);
                            self.refresh_vault_status(true);
                        }
                        Err(e) => self.handle_pin_err(e),
                    }
                } else {
                    self.vault.pin_error = Some("PINs didn't match".into());
                    self.pin_shake.trigger();
                    self.vault.screen = VaultScreen::Setup1;
                }
            }
            VaultScreen::Pin => {
                match vault::vault_unlock(pin, &self.ctx) {
                    Ok(()) => {
                        self.vault.screen = VaultScreen::List;
                        self.vault.pin_error = None;
                        self.focus_input(None);
                        self.refresh_vault_status(true);
                        self.run_vault_retry();
                    }
                    Err(e) => self.handle_pin_err(e),
                }
            }
            _ => {}
        }
    }

    fn handle_pin_err(&mut self, code: String) {
        self.pin_shake.trigger();
        if let Some(secs) = code
            .strip_prefix("lockout:")
            .or_else(|| code.strip_prefix("locked:"))
            .and_then(|s| s.parse::<u64>().ok())
        {
            self.vault.pin_wait_secs = secs;
            self.vault.pin_tick_at = Some(Instant::now());
            self.vault.pin_error = Some(format!("Too many tries – wait {secs} s"));
        } else {
            self.vault.pin_error = Some(crate::views::vault::vault_error_text(&code).to_string());
        }
    }

    fn run_vault_retry(&mut self) {
        let Some(retry) = self.vault.pending_retry.take() else { return };
        match retry {
            VaultRetry::Reveal(id) => self.vault_reveal_inner(id),
            VaultRetry::Copy(id, f) => self.vault_copy_inner(id, f),
            VaultRetry::Edit(id) => self.vault_edit_inner(id),
            VaultRetry::Delete(id) => self.vault_delete_inner(id),
            VaultRetry::SavePassword => self.vault_save_pw_inner(),
            VaultRetry::SaveTotp => self.vault_save_totp_inner(),
            VaultRetry::ToggleOptions { pin_pw, pin_totp } => self.vault_set_options(pin_pw, pin_totp),
            VaultRetry::SettingsChangePin => {
                self.vault.settings_pin_step = Some(VaultSettingsPinStep::NewPin);
            }
            VaultRetry::SettingsHelloEnable => self.handle_action(Action::SettingsVaultToggleHello),
            VaultRetry::SettingsHelloDisable => self.handle_action(Action::SettingsVaultToggleHello),
            VaultRetry::ToggleUnlock => {}
        }
    }

    fn vault_reveal_inner(&mut self, id: String) {
        match vault::vault_reveal(id.clone(), &self.ctx) {
            Ok(secret) => {
                self.vault
                    .revealed
                    .insert(id, (secret, Instant::now() + Duration::from_secs(15)));
            }
            Err(e) if e == "locked" => self.begin_vault_unlock(Some(VaultRetry::Reveal(id))),
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    fn vault_copy_inner(&mut self, id: String, field: String) {
        match vault::vault_copy(id.clone(), field.clone(), &self.ctx) {
            Ok(()) => {
                let lbl = if field == "username" { "User copied" } else { "Copied" };
                self.vault.feedback = Some((id, lbl.into(), Instant::now() + Duration::from_millis(1400)));
            }
            Err(e) if e == "locked" => self.begin_vault_unlock(Some(VaultRetry::Copy(id, field))),
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    fn vault_edit_inner(&mut self, id: String) {
        let secret = match vault::vault_reveal(id.clone(), &self.ctx) {
            Ok(s) => s,
            Err(e) if e == "locked" => {
                self.begin_vault_unlock(Some(VaultRetry::Edit(id)));
                return;
            }
            Err(_) => return,
        };
        if let Some(item) = self
            .vault
            .status
            .as_ref()
            .and_then(|s| s.items.iter().find(|i| i.id == id))
            .cloned()
        {
            self.vault.pw_edit_id = Some(id);
            self.vault.pw_name.set(&item.name);
            self.vault.pw_user.set(&item.username);
            self.vault.pw_secret.set(&secret);
            self.vault.pw_show_secret = false;
            self.vault.pw_generated = false;
            self.vault.screen = VaultScreen::PasswordForm;
            self.focus_input(Some("vp:name".into()));
        }
    }

    fn vault_delete_inner(&mut self, id: String) {
        let ok = self
            .vault
            .confirm_delete_id
            .as_ref()
            .is_some_and(|(cid, u)| cid == &id && *u > Instant::now());
        if !ok {
            self.vault.confirm_delete_id = Some((id, Instant::now() + Duration::from_secs(3)));
            return;
        }
        self.vault.confirm_delete_id = None;
        match vault::vault_delete(id.clone(), &self.ctx) {
            Ok(()) => self.refresh_vault_status(true),
            Err(e) if e == "locked" => self.begin_vault_unlock(Some(VaultRetry::Delete(id))),
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    fn vault_save_pw_inner(&mut self) {
        let name = self.vault.pw_name.text.trim().to_string();
        let user = self.vault.pw_user.text.trim().to_string();
        let secret = self.vault.pw_secret.text.clone();
        if name.is_empty() || secret.is_empty() {
            self.vault.notice = Some(("Name and password are required.".into(), Instant::now() + Duration::from_secs(3)));
            return;
        }
        let id_opt = self.vault.pw_edit_id.clone();
        match vault::vault_save_password(id_opt, name, user, secret, &self.ctx) {
            Ok(()) => {
                self.vault.screen = VaultScreen::List;
                self.vault.pw_edit_id = None;
                self.focus_input(None);
                self.refresh_vault_status(true);
            }
            Err(e) if e == "locked" => self.begin_vault_unlock(Some(VaultRetry::SavePassword)),
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    fn vault_save_totp_inner(&mut self) {
        let name = self.vault.totp_name.text.trim().to_string();
        let acc = self.vault.totp_account.text.trim().to_string();
        let sec = self.vault.totp_secret.text.trim().to_string();
        if name.is_empty() || (sec.is_empty() && self.vault.totp_scan.is_none()) {
            self.vault.notice = Some(("Service and secret key are required.".into(), Instant::now() + Duration::from_secs(3)));
            return;
        }
        let sec_opt = (!sec.is_empty()).then_some(sec);
        match vault::vault_add_totp(name, acc, sec_opt, &self.ctx) {
            Ok(()) => {
                self.vault.screen = VaultScreen::List;
                self.vault.totp_scan = None;
                self.focus_input(None);
                self.refresh_vault_status(true);
            }
            Err(e) if e == "locked" => self.begin_vault_unlock(Some(VaultRetry::SaveTotp)),
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    fn vault_set_options(&mut self, pin_pw: bool, pin_totp: bool) {
        match vault::vault_options(pin_pw, pin_totp, &self.ctx) {
            Ok(()) => self.refresh_vault_status(true),
            Err(e) if e == "locked" => {
                self.begin_vault_unlock(Some(VaultRetry::ToggleOptions { pin_pw, pin_totp }));
            }
            Err(e) => self.vault.notice = Some((crate::views::vault::vault_error_text(&e).into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    // ---------- Showcase Fixtures (for --dump-screenshots parity verification) ----------

    pub fn populate_showcase(&mut self) {
        self.showcase_mode = true;
        self.persisted.settings.units.clock = ClockFormat::H12;
        self.persisted.settings.design = DesignMode::Classic;
        self.persisted.settings.tools = vec![
            crate::state::ToolPref { id: "overview".into(), enabled: true },
            crate::state::ToolPref { id: "media".into(), enabled: true },
            crate::state::ToolPref { id: "timer".into(), enabled: true },
            crate::state::ToolPref { id: "todos".into(), enabled: true },
            crate::state::ToolPref { id: "notes".into(), enabled: true },
            crate::state::ToolPref { id: "clipboard".into(), enabled: true },
            crate::state::ToolPref { id: "shelf".into(), enabled: true },
            crate::state::ToolPref { id: "ask".into(), enabled: true },
            crate::state::ToolPref { id: "convert".into(), enabled: true },
            crate::state::ToolPref { id: "trading".into(), enabled: true },
            crate::state::ToolPref { id: "usage".into(), enabled: true },
            crate::state::ToolPref { id: "weather".into(), enabled: true },
            crate::state::ToolPref { id: "system".into(), enabled: true },
            crate::state::ToolPref { id: "discord".into(), enabled: true },
            crate::state::ToolPref { id: "vault".into(), enabled: true },
            crate::state::ToolPref { id: "apps".into(), enabled: true },
            crate::state::ToolPref { id: "launchpad".into(), enabled: true },
        ];
        // Media artwork bitmap (magenta-purple dusk gradient PNG data URL)
        let art = make_gradient_png_data_url(128, 128, [255, 138, 216], [123, 63, 228], [20, 8, 51]);
        self.media.np = Some(media::NowPlaying {
            title: "Midnight City".into(),
            artist: "M83".into(),
            artwork: Some(art.clone()),
            is_playing: true,
            position: 72.0,
            duration: 243.0,
            can_seek: true,
            app_id: "Spotify".into(),
        });
        self.media.received_at = Instant::now();
        self.media.eq_values = [0.46, 0.88, 0.62, 0.38];
        self.media.eq_enabled = true;
        self.media.accent_rgb = [213.0 / 255.0, 139.0 / 255.0, 255.0 / 255.0];
        self.accent_tween = ColorTween::new(self.media.accent_rgb);

        // Overview controls
        self.overview.focus = Some(controls::Focus { active: false, kind: "focus" });
        self.overview.volume = Some(controls::Volume { level: 0.64, muted: false });
        self.media.system_vol = self.overview.volume.clone();

        // Weather
        self.persisted.settings.weather = Some(WeatherPlace {
            name: "Amsterdam".into(),
            lat: 52.37,
            lon: 4.89,
            auto: false,
        });
        self.weather.forecast = Some(Forecast {
            current: CurrentWeather { temp: 18.0, feels: 17.0, code: 1, wind: 14.0, day: true },
            daily: vec![
                DailyForecast { date: "2026-10-05".into(), code: 1, max: 19.0, min: 11.0, rain: 10 },
                DailyForecast { date: "2026-10-06".into(), code: 2, max: 17.0, min: 10.0, rain: 20 },
                DailyForecast { date: "2026-10-07".into(), code: 61, max: 14.0, min: 9.0, rain: 75 },
                DailyForecast { date: "2026-10-08".into(), code: 0, max: 18.0, min: 8.0, rain: 0 },
                DailyForecast { date: "2026-10-09".into(), code: 1, max: 20.0, min: 11.0, rain: 5 },
                DailyForecast { date: "2026-10-10".into(), code: 3, max: 16.0, min: 10.0, rain: 30 },
                DailyForecast { date: "2026-10-11".into(), code: 2, max: 17.0, min: 9.0, rain: 15 },
            ],
        });

        // Todos / Notes / Timer
        self.persisted.todos = vec![
            TodoItem { id: "1".into(), text: "Ship pure Rust renderer".into(), done: false, starred: true },
            TodoItem { id: "2".into(), text: "Compare screenshots against reference".into(), done: false, starred: false },
            TodoItem { id: "3".into(), text: "Remove WebView2 dependencies".into(), done: true, starred: false },
        ];
        self.persisted.note = "Meeting notes:\n- Zero WebView2 overhead\n- Direct2D + DirectComposition".into();
        self.notes.buffer = TextBuffer::new(&self.persisted.note);
        self.notes.buffer.multiline = true;

        // Clipboard
        let now = now_ms();
        let photo = make_gradient_png_data_url(160, 120, [255, 154, 90], [194, 65, 122], [43, 42, 110]);
        let shot = make_gradient_png_data_url(160, 90, [60, 123, 255], [29, 63, 166], [5, 10, 28]);
        self.clipboard.items = vec![
            clipboard::ClipItem { id: 1, kind: "image".into(), text: "4032 × 3024".into(), thumbnail: Some(photo), copied_at: now - 8_000, folders: 0 },
            clipboard::ClipItem { id: 2, kind: "link".into(), text: "https://github.com/Linux5Real/L4-Windows-NotchBar".into(), thumbnail: None, copied_at: now - 130_000, folders: 0 },
            clipboard::ClipItem { id: 3, kind: "text".into(), text: "export const open = spring(0.42, 0.24);".into(), thumbnail: None, copied_at: now - 380_000, folders: 0 },
            clipboard::ClipItem { id: 4, kind: "text".into(), text: "Rijksmuseum, Museumstraat 1, 1071 XX Amsterdam".into(), thumbnail: None, copied_at: now - 1_100_000, folders: 0 },
            clipboard::ClipItem { id: 5, kind: "files".into(), text: "Q3-Report.pdf\nBudget-2027.xlsx".into(), thumbnail: None, copied_at: now - 2_500_000, folders: 0 },
            clipboard::ClipItem { id: 6, kind: "image".into(), text: "2560 × 1440".into(), thumbnail: Some(shot), copied_at: now - 6_800_000, folders: 0 },
        ];

        // Ask
        self.ask.messages = vec![
            ChatMessage { is_user: true, content: "How much RAM does Chrome usually use?".into() },
            ChatMessage { is_user: false, content: "Usually 3–6 GB. Chrome gives each site its own process: a light tab needs about 50–150 MB, heavy apps like Gmail, YouTube or Figma 300 MB to 1 GB each.".into() },
        ];

        // Trading
        let pts: Vec<trading::Point> = (0..24)
            .map(|i| trading::Point {
                t: now_ms() - (24 - i) * 3_600_000,
                value: 26300.0 + (i as f64 * 16.0) + ((i as f64 * 0.8).sin() * 90.0),
                pnl: 4000.0 + (i as f64 * 16.0) + ((i as f64 * 0.8).sin() * 90.0),
            })
            .collect();
        let snaps: Vec<trading::Snapshot> = (0..14)
            .map(|i| trading::Snapshot {
                date: format!("2026-10-{:02}", i + 1),
                value: 25600.0 + (i as f64 * 80.0) + ((i as f64 * 0.7).sin() * 140.0),
                invested: 22478.45,
                pnl: 3121.55 + (i as f64 * 80.0) + ((i as f64 * 0.7).sin() * 140.0),
            })
            .collect();
        self.trading.data = Some(trading::TradingData {
            currency: "EUR".into(),
            total_value: 26693.55,
            cash: 612.45,
            invested: 22478.45,
            current_value: 26081.10,
            unrealized: 4215.10,
            realized: 418.20,
            positions: vec![
                trading::Position { ticker: "VWCE".into(), name: "Vanguard FTSE All-World".into(), quantity: 72.0, average_price: 112.35, current_price: 138.4, price_currency: "EUR".into(), value: 9964.8, cost: 8089.2, pnl: 1875.6 },
                trading::Position { ticker: "NVDA".into(), name: "NVIDIA".into(), quantity: 38.0, average_price: 121.5, current_price: 183.2, price_currency: "USD".into(), value: 5950.1, cost: 3946.2, pnl: 2003.9 },
                trading::Position { ticker: "MSFT".into(), name: "Microsoft".into(), quantity: 9.0, average_price: 428.0, current_price: 512.3, price_currency: "USD".into(), value: 3940.8, cost: 3292.3, pnl: 648.5 },
            ],
            history: snaps,
            intraday: pts,
        });

        // System
        let stats = system::Stats {
            cpu: 31.0,
            cpu_name: "AMD Ryzen 7 7800X3D".into(),
            mem_used: 18_200_000_000,
            mem_total: 34_359_738_368,
            gpu: Some(42.0),
            gpu_name: Some("NVIDIA GeForce RTX 4080".into()),
            gpu_mem_used: 4_500_000_000,
            gpu_mem_total: 17_179_869_184,
            ping: Some(18),
        };
        for i in 0..40 {
            self.system.hist_cpu.push(22.0 + ((i as f32 * 0.35).sin() * 11.0).abs());
            self.system.hist_mem.push(51.0 + (i as f32 * 0.08));
            self.system.hist_gpu.push(35.0 + ((i as f32 * 0.25).cos() * 14.0).abs());
            self.system.hist_ping.push(16.0 + ((i as f32 * 0.5).sin() * 4.0).abs());
        }
        self.system.stats = Some(stats);
        self.system.fps = Some(144.0);

        // Usage
        self.usage.providers = vec![
            usage::Provider {
                id: "claude".into(),
                plan: Some("Max".into()),
                windows: vec![
                    usage::Window { kind: "session".into(), used_percent: 38.0, resets_at: Some(now + 7_200_000), window_secs: Some(18_000) },
                    usage::Window { kind: "weekly".into(), used_percent: 62.0, resets_at: Some(now + 172_800_000), window_secs: Some(604_800) },
                ],
                error: None,
                updated_at: now,
            },
            usage::Provider {
                id: "codex".into(),
                plan: Some("Pro".into()),
                windows: vec![
                    usage::Window { kind: "session".into(), used_percent: 22.0, resets_at: Some(now + 10_800_000), window_secs: Some(18_000) },
                ],
                error: None,
                updated_at: now,
            },
        ];

        // Discord
        self.snapshots.discord = discord::Snapshot {
            status: "ready".into(),
            error: None,
            call: Some(discord::Call {
                channel_id: "ch1".into(),
                channel_name: "Launch Prep".into(),
                guild_name: Some("Pixel Forge".into()),
                guild_icon: None,
                mute: false,
                deaf: false,
                speaking: true,
                members: vec![
                    discord::Member { id: "1".into(), name: "alex".into(), avatar: String::new(), speaking: true, muted: false },
                    discord::Member { id: "2".into(), name: "mira.codes".into(), avatar: String::new(), speaking: false, muted: false },
                    discord::Member { id: "3".into(), name: "kenji_42".into(), avatar: String::new(), speaking: false, muted: true },
                ],
            }),
        };

        // Apps & Launchpad
        self.apps.indexed = vec![
            apps::AppEntry { id: "vscode".into(), name: "Visual Studio Code".into(), target_path: "Code.exe".into(), lnk_path: String::new() },
            apps::AppEntry { id: "term".into(), name: "Windows Terminal".into(), target_path: "wt.exe".into(), lnk_path: String::new() },
            apps::AppEntry { id: "spot".into(), name: "Spotify".into(), target_path: "Spotify.exe".into(), lnk_path: String::new() },
            apps::AppEntry { id: "disc".into(), name: "Discord".into(), target_path: "Discord.exe".into(), lnk_path: String::new() },
            apps::AppEntry { id: "edge".into(), name: "Microsoft Edge".into(), target_path: "msedge.exe".into(), lnk_path: String::new() },
            apps::AppEntry { id: "calc".into(), name: "Calculator".into(), target_path: "calc.exe".into(), lnk_path: String::new() },
        ];
        self.persisted.apps_pinned = vec!["vscode".into(), "term".into()];
        self.persisted.apps_recent = vec!["spot".into(), "disc".into()];
        let lp_colors: [(&str, [u8; 3], [u8; 3]); 7] = [
            ("Code", [45, 140, 255], [14, 72, 180]),
            ("Terminal", [60, 60, 64], [20, 20, 24]),
            ("Spotify", [30, 215, 96], [16, 110, 50]),
            ("Discord", [88, 101, 242], [44, 52, 140]),
            ("Figma", [242, 78, 30], [162, 89, 255]),
            ("Docs", [255, 190, 50], [220, 120, 20]),
            ("GitHub", [90, 90, 100], [32, 32, 36]),
        ];
        self.persisted.launchpad = lp_colors
            .iter()
            .enumerate()
            .map(|(i, (title, c1, c2))| LaunchpadEntry {
                id: format!("lp-{i}"),
                title: (*title).into(),
                target: format!("{title}.exe"),
                kind: "exe".into(),
                icon: Some(make_gradient_png_data_url(96, 96, *c1, *c2, *c2)),
                source_app_id: None,
                group: None,
                created_at: now,
            })
            .collect();

        // Vault
        self.vault.status = Some(vault::Status {
            has_pin: true,
            unlocked: true,
            hello: false,
            pin_passwords: false,
            pin_totp: false,
            locked_for: 0,
            unreadable: false,
            items: vec![
                vault::ItemInfo { id: "v1".into(), kind: vault::Kind::Password, name: "GitHub".into(), username: "akito@dev.io".into(), period: 30 },
                vault::ItemInfo { id: "v2".into(), kind: vault::Kind::Password, name: "Cloudflare".into(), username: "admin@notch.app".into(), period: 30 },
                vault::ItemInfo { id: "v3".into(), kind: vault::Kind::Totp, name: "GitHub".into(), username: "akito".into(), period: 30 },
            ],
        });
        self.vault.codes.insert(
            "v3".into(),
            vault::Code { id: "v3".into(), code: "482910".into(), remaining: 21, period: 30 },
        );

        let _ = Path::new("");
    }
}

fn slider_value_at(x: f32, rect: Rect, min: f32, max: f32, step: f32) -> f32 {
    let t = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
    let raw = min + t * (max - min);
    if step > 0.0 {
        ((raw / step).round() * step).clamp(min, max)
    } else {
        raw.clamp(min, max)
    }
}

fn clamp_unit_level(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn seek_seconds_from_slider(ratio: f32, duration: f64) -> f64 {
    if !ratio.is_finite() || !duration.is_finite() || duration <= 0.0 {
        0.0
    } else {
        (ratio.clamp(0.0, 1.0) as f64) * duration
    }
}

const VOLUME_POLL_INTERVAL: Duration = Duration::from_millis(200);
const MIXER_POLL_INTERVAL: Duration = Duration::from_millis(1500);
const MIXER_TIMEOUT: Duration = Duration::from_millis(2500);

#[allow(clippy::too_many_arguments)]
fn should_poll_volume(
    open: bool,
    tab: &str,
    mixer_open: bool,
    dragging_vol: bool,
    slider_active: bool,
    now: Instant,
    last_poll: Instant,
    in_flight: bool,
) -> bool {
    let visible = open && (tab == "overview" || (tab == "media" && mixer_open));
    visible && !dragging_vol && !slider_active && !in_flight && now.duration_since(last_poll) >= VOLUME_POLL_INTERVAL
}

fn should_poll_mixer(
    open: bool,
    tab_is_media: bool,
    now: Instant,
    last_poll: Instant,
    in_flight_since: Option<Instant>,
    poll_interval: Duration,
) -> bool {
    open && tab_is_media && in_flight_since.is_none() && now.duration_since(last_poll) >= poll_interval
}

fn should_accept_mixer_result(mixer_open: bool, req_gen: u64, current_gen: u64) -> bool {
    mixer_open && req_gen == current_gen
}

fn mixer_rows_changed(old: &[mixer::AppVolume], new: &[mixer::AppVolume]) -> bool {
    if old.len() != new.len() {
        return true;
    }
    old.iter().zip(new.iter()).any(|(a, b)| {
        a.id != b.id
            || a.name != b.name
            || a.muted != b.muted
            || a.media != b.media
            || (a.level - b.level).abs() >= 0.004
            || a.icon.as_deref() != b.icon.as_deref()
    })
}

fn mixer_panel_rows(app_count: usize, has_system_vol: bool) -> usize {
    app_count
        .saturating_add(usize::from(has_system_vol))
        .min(crate::views::now_playing::MIXER_MAX_ROWS)
}

fn is_pure_ctrl(ctrl: bool, alt: bool) -> bool {
    ctrl && !alt
}

fn primary_mouse_button_down() -> bool {
    unsafe {
        let swapped = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_SWAPBUTTON,
        ) != 0;
        let vk = if swapped {
            windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON
        } else {
            windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON
        };
        (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk.0 as i32) as u16) & 0x8000
            != 0
    }
}

#[cfg(test)]
mod batch2_app_tests {
    use super::mixer_panel_rows;

    #[test]
    fn mixer_height_counts_system_row() {
        assert_eq!(mixer_panel_rows(0, true), 1);
        assert_eq!(mixer_panel_rows(2, true), 3);
        assert_eq!(mixer_panel_rows(5, true), 5);
    }

    #[test]
    fn mixer_poll_respects_open_interval_and_inflight() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let interval = Duration::from_millis(1500);
        assert!(!super::should_poll_mixer(false, true, t0 + interval, t0, None, interval));
        assert!(!super::should_poll_mixer(true, false, t0 + interval, t0, None, interval));
        assert!(!super::should_poll_mixer(true, true, t0 + Duration::from_millis(1499), t0, None, interval));
        assert!(super::should_poll_mixer(true, true, t0 + interval, t0, None, interval));
        assert!(!super::should_poll_mixer(true, true, t0 + Duration::from_secs(5), t0, Some(t0), interval));

        assert!(super::should_accept_mixer_result(true, 4, 4));
        assert!(!super::should_accept_mixer_result(false, 4, 4));
        assert!(!super::should_accept_mixer_result(true, 3, 4));
    }

    #[test]
    fn volume_poll_uses_200ms_interval_and_visibility_guards() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        assert!(!super::should_poll_volume(false, "overview", false, false, false, t0 + Duration::from_secs(5), t0, false));
        assert!(!super::should_poll_volume(true, "media", false, false, false, t0 + Duration::from_secs(5), t0, false));
        assert!(!super::should_poll_volume(true, "overview", false, false, false, t0 + Duration::from_millis(199), t0, false));
        assert!(super::should_poll_volume(true, "overview", false, false, false, t0 + Duration::from_millis(200), t0, false));
        assert!(super::should_poll_volume(true, "media", true, false, false, t0 + Duration::from_millis(200), t0, false));
        assert!(!super::should_poll_volume(true, "overview", false, true, false, t0 + Duration::from_secs(5), t0, false));
        assert!(!super::should_poll_volume(true, "overview", false, false, false, t0 + Duration::from_secs(5), t0, true));
    }

    #[test]
    fn tooltip_clears_on_collapse_focus_or_missing_anchor() {
        use super::{tooltip_decision, TooltipDecision};
        assert_eq!(tooltip_decision(false, false, true, 900), TooltipDecision::HideAndClear);
        assert_eq!(tooltip_decision(true, true, true, 900), TooltipDecision::HideAndClear);
        assert_eq!(tooltip_decision(true, false, false, 900), TooltipDecision::HideAndClear);
        assert_eq!(tooltip_decision(true, false, true, 300), TooltipDecision::Wait);
        assert_eq!(tooltip_decision(true, false, true, 520), TooltipDecision::Show);
    }
}

#[cfg(test)]
mod batch1_tests {
    use super::{clamp_unit_level, is_pure_ctrl, seek_seconds_from_slider};

    #[test]
    fn unit_level_does_not_divide_by_100() {
        assert!((clamp_unit_level(0.5) - 0.5).abs() < 1e-6);
        assert!((clamp_unit_level(1.0) - 1.0).abs() < 1e-6);
        assert!((clamp_unit_level(f32::NAN) - 0.0).abs() < 1e-6);
        assert!((clamp_unit_level(-0.2) - 0.0).abs() < 1e-6);
        assert!((clamp_unit_level(1.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn seek_slider_maps_ratio_to_seconds() {
        assert!((seek_seconds_from_slider(0.5, 180.0) - 90.0).abs() < 1e-4);
        assert!((seek_seconds_from_slider(1.0, 200.0) - 200.0).abs() < 1e-4);
        assert!((seek_seconds_from_slider(0.5, 0.0) - 0.0).abs() < 1e-6);
        assert!((seek_seconds_from_slider(f32::NAN, 180.0) - 0.0).abs() < 1e-6);
    }

    #[test]
    fn altgr_is_not_treated_as_ctrl() {
        assert!(is_pure_ctrl(true, false));
        assert!(!is_pure_ctrl(true, true));
        assert!(!is_pure_ctrl(false, false));
    }
}

fn make_gradient_png_data_url(w: u32, h: u32, c0: [u8; 3], c1: [u8; 3], c2: [u8; 3]) -> String {
    use base64::Engine;
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        let ty = y as f32 / (h - 1).max(1) as f32;
        for x in 0..w {
            let tx = x as f32 / (w - 1).max(1) as f32;
            let t = (tx * 0.45 + ty * 0.55).clamp(0.0, 1.0);
            let (a, b, f) = if t < 0.5 { (c0, c1, t * 2.0) } else { (c1, c2, (t - 0.5) * 2.0) };
            img.put_pixel(
                x,
                y,
                image::Rgba([
                    (a[0] as f32 + (b[0] as f32 - a[0] as f32) * f) as u8,
                    (a[1] as f32 + (b[1] as f32 - a[1] as f32) * f) as u8,
                    (a[2] as f32 + (b[2] as f32 - a[2] as f32) * f) as u8,
                    255,
                ]),
            );
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    let _ = img.write_to(&mut png, image::ImageFormat::Png);
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    )
}

async fn fetch_forecast_json(url: &str) -> Result<Forecast, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let cur = &v["current"];
    let daily_v = &v["daily"];
    let times = daily_v["time"].as_array().ok_or("missing daily.time")?;
    let mut daily = Vec::with_capacity(times.len());
    for (i, d) in times.iter().enumerate() {
        daily.push(DailyForecast {
            date: d.as_str().unwrap_or("").to_string(),
            code: daily_v["weather_code"][i].as_i64().unwrap_or(0) as i32,
            max: daily_v["temperature_2m_max"][i].as_f64().unwrap_or(0.0),
            min: daily_v["temperature_2m_min"][i].as_f64().unwrap_or(0.0),
            rain: daily_v["precipitation_probability_max"][i].as_i64().unwrap_or(0) as i32,
        });
    }
    Ok(Forecast {
        current: CurrentWeather {
            temp: cur["temperature_2m"].as_f64().unwrap_or(0.0),
            feels: cur["apparent_temperature"].as_f64().unwrap_or(0.0),
            code: cur["weather_code"].as_i64().unwrap_or(0) as i32,
            wind: cur["wind_speed_10m"].as_f64().unwrap_or(0.0),
            day: cur["is_day"].as_i64().unwrap_or(1) == 1,
        },
        daily,
    })
}

async fn fetch_ip_place() -> Option<(String, f64, f64)> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    for url in ["https://get.geojs.io/v1/ip/geo.json", "https://ipwho.is/"] {
        if let Ok(resp) = client.get(url).send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                let city = v["city"].as_str().unwrap_or("").trim();
                let lat = v["latitude"]
                    .as_f64()
                    .or_else(|| v["latitude"].as_str().and_then(|s| s.parse().ok()));
                let lon = v["longitude"]
                    .as_f64()
                    .or_else(|| v["longitude"].as_str().and_then(|s| s.parse().ok()));
                if let (false, Some(lat), Some(lon)) = (city.is_empty(), lat, lon) {
                    if lat.is_finite() && lon.is_finite() {
                        return Some((city.to_string(), lat, lon));
                    }
                }
            }
        }
    }
    None
}

async fn fetch_geocode(q: &str) -> Result<Vec<PlaceCandidate>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let resp: serde_json::Value = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", q), ("count", "4"), ("language", "en")])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(arr) = resp["results"].as_array() {
        for p in arr {
            let name = p["name"].as_str().unwrap_or("").to_string();
            let admin = p["admin1"].as_str().unwrap_or("");
            let country = p["country"].as_str().unwrap_or("");
            let detail = [admin, country]
                .iter()
                .filter(|s| !s.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            let lat = p["latitude"].as_f64().unwrap_or(0.0);
            let lon = p["longitude"].as_f64().unwrap_or(0.0);
            if !name.is_empty() {
                out.push(PlaceCandidate { name, detail, lat, lon });
            }
        }
    }
    Ok(out)
}
