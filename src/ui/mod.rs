pub mod text_edit;
pub mod theme;
pub mod widgets;

use std::collections::HashMap;

use crate::gfx::{Canvas, Color, IconId, Rect};
use crate::gfx::motion::SpringVal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Default,
    Pointer,
    IBeam,
    Grab,
    Grabbing,
}

#[derive(Clone, Debug)]
pub enum Action {
    // Shell
    NotchClick,
    TogglePin,
    EnterFocusMode,
    NavigateTab(String),
    ToggleSettings,
    OpenSettingsSection(String),
    DismissNotice,
    // Overview
    TogglePresentation,
    ToggleFocusDnd,
    ToggleMasterMute,
    SetMasterVolume(f32),
    // Media
    MediaOpenSource,
    MediaPrev,
    MediaToggle,
    MediaNext,
    MediaToggleMixer,
    MixerToggleMute(String), // "system" or app id
    MixerSetLevel(String, f32),
    MediaSeek(f32),
    // Timer
    TimerMode(crate::state::TimerMode),
    TimerPreset(u64),
    TimerEditCustom,
    TimerSubmitCustom,
    TimerCancelCustom,
    TimerStartPause,
    TimerReset,
    TimerSilence,
    TimerDismiss,
    // Todos
    TodoAdd,
    TodoToggle(String),
    TodoStar(String),
    TodoDelete(String),
    // Clipboard
    ClipFilter(String),
    ClipClear,
    ClipCardClick(u64),
    ClipCopy(u64),
    ClipRemove(u64),
    ClipClosePreview,
    // Shelf
    ShelfPasteHint,
    ShelfCopyAll,
    ShelfClear,
    ShelfOpen(String),
    ShelfReveal(String),
    ShelfCopy(String),
    ShelfRemove(String),
    // Ask
    AskClear,
    AskQuickAction(usize),
    AskSendOrStop,
    AskCopyMsg(usize),
    // Convert
    ConvertMode(bool), // true = units
    ConvertTarget(String),
    ConvertSize(u32),
    ConvertQuality(f32),
    ConvertStart,
    ConvertClear,
    ConvertReveal(String),
    ConvertReset,
    UnitCategory(String),
    UnitSwap,
    UnitSelectFromOpen,
    UnitSelectToOpen,
    UnitPickFrom(String),
    UnitPickTo(String),
    // Trading
    TradingRange(String),
    TradingRefresh,
    // Usage
    UsageRefresh,
    // Weather
    WeatherOpenSearch,
    WeatherCancelSearch,
    WeatherDetectIp,
    WeatherPickPlace(usize),
    // Discord
    DiscordAction(String),
    // Vault
    VaultKind(bool), // true = totp
    VaultToggleLock,
    VaultOpenAdd,
    VaultReset,
    VaultCancelFlow,
    VaultHelloRetry,
    VaultReveal(String),
    VaultCopy(String, String),
    VaultEdit(String),
    VaultDelete(String),
    VaultSavePassword,
    VaultGeneratePassword,
    VaultGenDigitsToggle,
    VaultGenSymbolsToggle,
    VaultGenLength(f32),
    VaultScanQr,
    VaultDiscardScan,
    VaultSaveTotp,
    // Apps
    AppsClearQuery,
    AppsAdd,
    AppsLaunch(String),
    AppsTogglePin(String),
    AppsRemoveAdded(String),
    // Launchpad
    LpOpenAdd,
    LpLaunch(String),
    LpEdit(String),
    LpRunAdmin(String),
    LpDelete(String),
    LpFormBrowseTarget,
    LpFormBrowseIcon,
    LpFormClearIcon,
    LpFormPickSuggestion(usize),
    LpFormCancel,
    LpFormSubmit,
    // Settings
    SettingsPage(String),
    SettingsSetOpenMode(crate::state::OpenMode),
    SettingsSetHoverDelay(crate::state::HoverDelay),
    SettingsToggleAutostart,
    SettingsSetDesign(crate::state::DesignMode),
    SettingsSetClockFormat(crate::state::ClockFormat),
    SettingsToggleClockWhileMusic,
    SettingsSetVisibility(crate::state::VisibilityMode),
    SettingsOpenMonitorSelect,
    SettingsPickMonitor(Option<String>),
    SettingsResetOffset,
    SettingsSetIdleStyle(crate::state::IdleStyle),
    SettingsToggleFocusMode,
    SettingsSetFocusStyle(crate::state::FocusStyle),
    SettingsSetGamingMode(crate::state::GamingMode),
    SettingsUnlockFps,
    SettingsTogglePrivacyDots,
    SettingsTogglePresentation,
    SettingsTogglePresentationAuto,
    SettingsToggleTool(String),
    SettingsToggleLyrics,
    SettingsWeatherMode(bool), // true = auto
    SettingsTempUnit(crate::state::TempUnit),
    SettingsWeatherToggleCity,
    SettingsAlarmPreviewToggle,
    SettingsAlarmSelectOpen,
    SettingsAlarmPick(crate::audio_alarm::AlarmSound),
    SettingsAlarmVolume(f32),
    SettingsAlarmDuration(i32),
    SettingsVaultSetup,
    SettingsVaultToggleHello,
    SettingsVaultTogglePinPw,
    SettingsVaultTogglePinTotp,
    SettingsVaultChangePin,
    SettingsVaultReset,
    SettingsAskProvider(crate::state::AskProvider),
    SettingsAskEffort(crate::state::AskEffort),
    SettingsUsageToggle(String),
    SettingsDiscordSaveClientId,
    SettingsTradingEnv(crate::state::TradingEnv),
    SettingsSecretSaveOrDelete(String),
    SettingsSecretToggleEye(String),
    // Generic popup / field controls
    FocusInput(String),
    ToggleFieldEye(String),
    ClosePopup,
}

#[derive(Clone, Debug)]
pub enum HitKind {
    Click(Action),
    RightClick(Action),
    Slider { id: String, rect: Rect, min: f32, max: f32, step: f32, on_change: SliderTarget },
    DragHandle,
    HoverId(String),
    LaunchpadTile(String),
    ToolReorderRow(String),
}

#[derive(Clone, Debug)]
pub enum SliderTarget {
    MasterVolume,
    MixerApp(String),
    MediaSeek,
    ConvertQuality,
    VaultGenLen,
    AlarmVolume,
}

#[derive(Clone, Debug)]
pub struct HitZone {
    pub id: String,
    pub rect: Rect,
    pub kind: HitKind,
    pub cursor: CursorKind,
    pub tooltip: Option<String>,
    pub interactive: bool, // false for NotchShape background (allows triple-click focus exit)
    pub layer: u8,         // 0 = base, 1 = content, 2 = overlay/popover
}

#[derive(Clone, Debug)]
pub struct ScrollZone {
    pub id: String,
    pub rect: Rect,
    pub max_scroll: f32,
    pub horizontal: bool,
}

pub struct UiFrame {
    pub hits: Vec<HitZone>,
    pub scrolls: Vec<ScrollZone>,
    clip_stack: Vec<Rect>,
    pub hovered_id: Option<String>,
    pub pressed_id: Option<String>,
    pub focused_input: Option<String>,
    pub mx: f32,
    pub my: f32,
    pub caret_blink_on: bool,
    pub anim_time: f32,
    pub pills: HashMap<String, SpringVal>,
    pub switches: HashMap<String, SpringVal>,
}

impl Default for UiFrame {
    fn default() -> Self {
        Self {
            hits: Vec::new(),
            scrolls: Vec::new(),
            clip_stack: Vec::new(),
            hovered_id: None,
            pressed_id: None,
            focused_input: None,
            mx: -9999.0,
            my: -9999.0,
            caret_blink_on: true,
            anim_time: 0.0,
            pills: HashMap::new(),
            switches: HashMap::new(),
        }
    }
}

impl UiFrame {
    pub fn begin_frame(&mut self) {
        self.hits.clear();
        self.scrolls.clear();
        self.clip_stack.clear();
    }

    pub fn push_clip(&mut self, r: Rect) {
        let eff = if let Some(prev) = self.clip_stack.last().copied() {
            intersect_rect(prev, r)
        } else {
            r
        };
        self.clip_stack.push(eff);
    }

    pub fn pop_clip(&mut self) {
        let _ = self.clip_stack.pop();
    }

    fn clip_hit(&self, r: Rect) -> Option<Rect> {
        let Some(clip) = self.clip_stack.last().copied() else {
            return (r.w > 0.0 && r.h > 0.0).then_some(r);
        };
        let inter = intersect_rect(clip, r);
        (inter.w > 0.0 && inter.h > 0.0).then_some(inter)
    }

    pub fn push_hit(&mut self, mut zone: HitZone) {
        let Some(r) = self.clip_hit(zone.rect) else {
            return;
        };
        zone.rect = r;
        self.hits.push(zone);
    }

    pub fn click(&mut self, id: impl Into<String>, rect: Rect, action: Action) {
        let Some(rect) = self.clip_hit(rect) else {
            return;
        };
        self.hits.push(HitZone {
            id: id.into(),
            rect,
            kind: HitKind::Click(action),
            cursor: CursorKind::Pointer,
            tooltip: None,
            interactive: true,
            layer: 1,
        });
    }

    pub fn click_tip(&mut self, id: impl Into<String>, rect: Rect, action: Action, tip: impl Into<String>) {
        let Some(rect) = self.clip_hit(rect) else {
            return;
        };
        self.hits.push(HitZone {
            id: id.into(),
            rect,
            kind: HitKind::Click(action),
            cursor: CursorKind::Pointer,
            tooltip: Some(tip.into()),
            interactive: true,
            layer: 1,
        });
    }

    pub fn click_layer(&mut self, id: impl Into<String>, rect: Rect, action: Action, layer: u8) {
        let Some(rect) = self.clip_hit(rect) else {
            return;
        };
        self.hits.push(HitZone {
            id: id.into(),
            rect,
            kind: HitKind::Click(action),
            cursor: CursorKind::Pointer,
            tooltip: None,
            interactive: true,
            layer,
        });
    }

    pub fn click_layer_cursor(&mut self, id: impl Into<String>, rect: Rect, action: Action, cursor: CursorKind, layer: u8) {
        let Some(rect) = self.clip_hit(rect) else {
            return;
        };
        self.hits.push(HitZone {
            id: id.into(),
            rect,
            kind: HitKind::Click(action),
            cursor,
            tooltip: None,
            interactive: true,
            layer,
        });
    }

    pub fn input_hit(&mut self, id: impl Into<String>, rect: Rect, layer: u8) {
        let Some(rect) = self.clip_hit(rect) else {
            return;
        };
        let id_s = id.into();
        self.hits.push(HitZone {
            id: format!("in:{id_s}"),
            rect,
            kind: HitKind::Click(Action::FocusInput(id_s)),
            cursor: CursorKind::IBeam,
            tooltip: None,
            interactive: true,
            layer,
        });
    }

    pub fn scroll_area(&mut self, id: impl Into<String>, rect: Rect, max_scroll: f32, horizontal: bool) {
        self.scrolls.push(ScrollZone {
            id: id.into(),
            rect,
            max_scroll: max_scroll.max(0.0),
            horizontal,
        });
    }

    pub fn is_hovered(&self, id: &str) -> bool {
        self.hovered_id.as_deref() == Some(id)
    }

    pub fn is_pressed(&self, id: &str) -> bool {
        self.pressed_id.as_deref() == Some(id)
    }

    pub fn press_scale(&self, id: &str, wide: bool) -> f32 {
        if self.is_pressed(id) {
            if wide { 0.985 } else { 0.94 }
        } else {
            1.0
        }
    }

    pub fn pill_pos(&mut self, key: &str, target: f32) -> f32 {
        let sp = self.pills.entry(key.to_string()).or_insert_with(|| SpringVal::new(target));
        sp.set_target(target, crate::gfx::motion::SPRING_SNAPPY);
        sp.value
    }

    pub fn switch_pos(&mut self, key: &str, checked: bool) -> f32 {
        let target = if checked { 1.0 } else { 0.0 };
        let sp = self.switches.entry(key.to_string()).or_insert_with(|| SpringVal::new(target));
        sp.set_target(target, crate::gfx::motion::SPRING_SNAPPY);
        sp.value
    }

    pub fn step_animations(&mut self, dt: f32) -> bool {
        let mut active = false;
        for sp in self.pills.values_mut() {
            if sp.step(dt) { active = true; }
        }
        for sp in self.switches.values_mut() {
            if sp.step(dt) { active = true; }
        }
        active
    }

    pub fn hit_test_top(&self, x: f32, y: f32) -> Option<&HitZone> {
        let mut best: Option<&HitZone> = None;
        for z in self.hits.iter().rev() {
            if z.rect.contains(x, y) {
                match best {
                    None => best = Some(z),
                    Some(b) if z.layer > b.layer => best = Some(z),
                    _ => {}
                }
            }
        }
        best
    }

    pub fn hovered_in_rect(&self, r: Rect) -> bool {
        r.contains(self.mx, self.my)
    }
}

#[derive(Clone, Debug)]
pub struct SelectOption {
    pub label: String,
    pub action: Action,
    pub selected: bool,
    pub icon: Option<IconId>,
}

#[derive(Clone, Debug)]
pub struct SelectPopup {
    pub id: String,
    pub anchor: Rect,
    pub options: Vec<SelectOption>,
    pub scroll: f32,
}

#[derive(Clone, Debug)]
pub struct ContextMenuItem {
    pub label: String,
    pub icon: IconId,
    pub action: Action,
    pub danger: bool,
    pub divider_before: bool,
}

#[derive(Clone, Debug)]
pub struct ContextMenuPopup {
    pub x: f32,
    pub y: f32,
    pub items: Vec<ContextMenuItem>,
}

/// Computes a tooltip rect positioned next to `anchor` and clamped inside `(canvas_w, canvas_h)`.
pub fn clamp_tooltip_rect(anchor: Rect, w: f32, h: f32, canvas_w: f32, canvas_h: f32) -> Rect {
    let margin = 8.0;
    let max_x = (canvas_w - w - margin).max(margin);
    let max_y = (canvas_h - h - margin).max(margin);
    let x = (anchor.cx() - w * 0.5).clamp(margin, max_x);
    let below = anchor.bottom() + 6.0;
    let y = if below + h + margin <= canvas_h {
        below
    } else {
        (anchor.y - h - 6.0).clamp(margin, max_y)
    };
    Rect::new(x, y.clamp(margin, max_y), w, h)
}

/// Draws subtle hover tooltip anchored next to its hit zone and clamped inside the window.
pub fn draw_tooltip(canvas: &mut Canvas<'_>, text: &str, anchor: Rect, design: crate::state::DesignMode) {
    if text.is_empty() { return; }
    let st = theme::caption(design).weight(500);
    let (tw, _) = canvas.measure_text(text, st, 280.0);
    let w = (tw + 14.0).min(294.0);
    let h = 22.0;
    let r = clamp_tooltip_rect(anchor, w, h, canvas.w, canvas.h);
    canvas.draw_rrect_shadow(r, 6.0, 4.0, 8.0, Color::rgba(0, 0, 0, 0.55));
    canvas.fill_rrect(r, 6.0, theme::ELEVATED);
    canvas.stroke_rrect(r, 6.0, 1.0, theme::SEPARATOR);
    canvas.draw_text(text, r.inset(7.0, 0.0), st, theme::LABEL, crate::gfx::Align::Center, crate::gfx::VAlign::Middle);
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

#[cfg(test)]
mod batch2_tests {
    use super::{Action, Rect, UiFrame};

    #[test]
    fn clip_stack_drops_outside_hits_and_clamps_partial_hits() {
        let mut ui = UiFrame::default();
        ui.push_clip(Rect::new(0.0, 100.0, 200.0, 100.0));
        ui.click("above", Rect::new(10.0, 10.0, 50.0, 20.0), Action::ClosePopup);
        ui.click("partial", Rect::new(10.0, 90.0, 50.0, 30.0), Action::ClosePopup);
        ui.pop_clip();
        assert!(ui.hit_test_top(20.0, 20.0).is_none());
        assert!(ui.hit_test_top(20.0, 95.0).is_none());
        assert_eq!(ui.hit_test_top(20.0, 105.0).map(|z| z.id.as_str()), Some("partial"));
    }

    #[test]
    fn tooltip_rect_stays_clamped_inside_window() {
        use super::clamp_tooltip_rect;
        let near_right = clamp_tooltip_rect(Rect::new(720.0, 10.0, 28.0, 28.0), 160.0, 22.0, 760.0, 560.0);
        assert!(near_right.right() <= 752.0);
        assert!(near_right.y >= 44.0);
        let near_bottom = clamp_tooltip_rect(Rect::new(200.0, 530.0, 28.0, 28.0), 120.0, 22.0, 760.0, 560.0);
        assert!(near_bottom.bottom() <= 552.0);
        assert!(near_bottom.y < 530.0);
    }
}
