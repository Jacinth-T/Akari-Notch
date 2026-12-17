import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion, Reorder } from "motion/react";
import {
  ArrowsInLineHorizontal,
  CheckCircle,
  DotsSixVertical,
  Keyboard,
  LockSimple,
  Monitor,
  Play,
  Plugs,
  SlidersHorizontal,
  Sparkle,
  SquaresFour,
  SignOut,
  Stop,
  Wrench,
  type Icon,
} from "@phosphor-icons/react";
import { content, fade, springs } from "../../design/motion";
import { alarmSounds, playAlarm, stopAlarm, type AlarmDuration } from "../../lib/sound";
import { nav } from "../../notch/nav";
import { tabs } from "../../notch/tabs";
import { autostart, display, secrets, unlockFps, type MonitorInfo, type SecretName, type UsageId } from "../../platform/services";
import { settings, updateAsk, updateSettings, type AskProvider } from "../../settings/store";
import { BrandLogo, brandName } from "../../ui/brands";
import { Button, Group, Row, Segmented, Select, Slider, Switch, TextField } from "../../ui/controls";
import { effortLevels, providerInfo } from "../ask/providers";
import { discordState, reconnectDiscord } from "../discord/store";
import { fps } from "../system/gaming";
import { PlaceSearch } from "../weather/WeatherView";
import { VaultSettings } from "../vault/VaultSettings";
import { detectPlace } from "../weather/store";
import { focusMode, setFocusMode } from "../../notch/focus";


import { privacy, togglePresentation, usePresenting } from "../privacy/store";

type PageId = "general" | "display" | "tools" | "options" | "ai" | "accounts";

const pages: { id: PageId; label: string; icon: Icon }[] = [
  { id: "general", label: "General", icon: SlidersHorizontal },
  { id: "display", label: "Display", icon: Monitor },
  { id: "tools", label: "Tools", icon: SquaresFour },
  { id: "options", label: "Tool options", icon: Wrench },
  { id: "ai", label: "AI", icon: Sparkle },
  { id: "accounts", label: "Connections", icon: Plugs },
];

/** Deep links from other tools (`navigate("settings", "<section>")`) → page holding that section. */
const sectionPage: Record<string, PageId> = {
  weather: "options",
  display: "display",
  presentation: "display",
  alarm: "options",
  ask: "ai",
  usage: "ai",
  discord: "accounts",
  trading: "accounts",
  vault: "options",
};

/** Last open page survives closing/opening the notch (the component is rebuilt). */
let savedPage: PageId = "general";

/**
 * Settings like macOS: categories on the left, only their content on the right.
 * Other tools jump straight to their section via `navigate("settings", "<section>")`.
 */
export function SettingsView() {
  const { section } = nav.use();
  const [page, setPageState] = useState<PageId>(() => (section && sectionPage[section]) || savedPage);
  const scroller = useRef<HTMLDivElement>(null);
  const setPage = (p: PageId) => {
    savedPage = p;
    setPageState(p);
  };

  useEffect(() => {
    if (!section || !sectionPage[section]) return;
    setPage(sectionPage[section]);
    // The section only exists after the page switch.
    const id = window.setTimeout(
      () => scroller.current?.querySelector<HTMLElement>(`#settings-${section}`)?.scrollIntoView({ behavior: "smooth", block: "start" }),
      120,
    );
    return () => window.clearTimeout(id);
  }, [section]);

  return (
    <div className="flex h-full min-w-0 gap-3 px-4 pt-1 pb-3">
      <nav className="flex w-[136px] shrink-0 flex-col gap-0.5">
        {pages.map((p) => {
          const active = p.id === page;
          return (
            <button
              key={p.id}
              onClick={() => setPage(p.id)}
              aria-current={active ? "page" : undefined}
              className={`pressable relative flex h-8 items-center gap-2 rounded-[8px] px-2.5 text-left text-body transition-colors duration-150 ${
                active ? "text-label" : "text-label-3 hover:text-label-2"
              }`}
            >
              {active && <motion.span layoutId="settings-page" className="absolute inset-0 rounded-[8px] bg-fill-2" transition={springs.snappy} />}
              <p.icon size={15} weight={active ? "fill" : "bold"} className="relative shrink-0" />
              <span className="relative truncate">{p.label}</span>
            </button>
          );
        })}
      </nav>
      {/* Ref on the stable container: popLayout doesn't pass refs to the child. */}
      <div ref={scroller} className="relative min-w-0 flex-1">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.div
            key={page}
            className="absolute inset-0 flex flex-col gap-4 overflow-y-auto overflow-x-hidden pb-6 [scrollbar-width:none]"
            style={{ maskImage: "linear-gradient(180deg, #000 calc(100% - 28px), transparent)" }}
            initial={{ opacity: 0, filter: "blur(4px)" }}
            animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
            exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
          >
            {page === "general" && <General />}
            {page === "display" && (
              <>
                <Display />
                <Presentation />
              </>
            )}
            {page === "tools" && <Tools />}
            {page === "options" && (
              <>
                <Media />
                <Weather />
                <Alarm />
                <VaultSettings />
              </>
            )}
            {page === "ai" && (
              <>
                <Ask />
                <UsageProviders />
                <KeysNote />
              </>
            )}
            {page === "accounts" && (
              <>
                <Discord />
                <Trading />
                <KeysNote />
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

function KeysNote() {
  return (
    <div className="flex items-start gap-1.5 px-3 pb-1 text-caption text-label-4">
      <LockSimple size={11} weight="bold" className="mt-0.5 shrink-0" />
      Keys are stored in Windows Credential Manager. Everything stays on this PC.
    </div>
  );
}

function Ask() {
  const s = settings.use();
  return (
    <Group title="AI chat" id="settings-ask">
      <Row label="Provider">
        <Segmented<AskProvider>
          id="ask-provider"
          size="sm"
          value={s.ask.provider}
          onChange={(provider) => updateSettings({ ask: { ...s.ask, provider } })}
          options={(Object.keys(providerInfo) as AskProvider[]).map((p) => ({ value: p, label: providerInfo[p].label }))}
        />
      </Row>
      {s.ask.provider === "custom" && (
        <Row label="Base URL" hint="OpenAI-compatible, usually ends with /v1">
          <TextField
            value={s.ask.configs.custom.baseUrl}
            onChange={(baseUrl) => updateAsk("custom", { baseUrl: baseUrl.trim() })}
            placeholder="https://…/v1"
            width="w-52"
          />
        </Row>
      )}
      <SecretRow name={`ai.${s.ask.provider}` as SecretName} label="API key" />
      <Row label="Model" hint={s.ask.provider === "openrouter" ? "Model ID from openrouter.ai/models" : undefined}>
        <TextField
          value={s.ask.configs[s.ask.provider].model}
          onChange={(model) => updateAsk(s.ask.provider, { model: model.trim() })}
          placeholder={providerInfo[s.ask.provider].modelHint}
          width="w-52"
        />
      </Row>
      <Row label="Effort" hint="How thoroughly the model thinks">
        <Segmented
          id="ask-effort-settings"
          size="sm"
          value={s.ask.configs[s.ask.provider].effort}
          onChange={(effort) => updateAsk(s.ask.provider, { effort })}
          options={effortLevels}
        />
      </Row>
    </Group>
  );
}

function Trading() {
  const s = settings.use();
  return (
    <Group title="Trading 212" id="settings-trading">
      <Row label="Account">
        <Segmented
          id="t212-env"
          size="sm"
          value={s.trading.env}
          onChange={(env) => updateSettings({ trading: { env } })}
          options={[
            { value: "live", label: "Live" },
            { value: "demo", label: "Demo" },
          ]}
        />
      </Row>
      <SecretRow name="t212.key" label="API key" />
      <SecretRow name="t212.secret" label="API secret" hint="Only shown once when created" />
      <div className="px-3 py-2 text-caption text-label-3">
        In Trading 212: Settings → API (Beta) → create key. Permissions: account data and portfolio – nothing more is needed, the notch only reads.
      </div>
    </Group>
  );
}

function General() {
  const s = settings.use();
  const [auto, setAuto] = useState<boolean | null>(null);
  useEffect(() => {
    void autostart.get().then(setAuto);
  }, []);

  return (
    <>
      <Group title="Behavior">
        <Row label="Open on">
          <Segmented
            id="open-mode"
            size="sm"
            value={s.openMode}
            onChange={(openMode) => updateSettings({ openMode })}
            options={[
              { value: "hover", label: "Hover" },
              { value: "click", label: "Click" },
            ]}
          />
        </Row>
        <AnimatePresence initial={false}>
          {s.openMode === "hover" && (
            <motion.div initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }} transition={fade} className="overflow-hidden">
              <Row label="Hover delay">
                <Segmented
                  id="hover-delay"
                  size="sm"
                  value={s.hoverDelay}
                  onChange={(hoverDelay) => updateSettings({ hoverDelay })}
                  options={[
                    { value: "fast", label: "Fast" },
                    { value: "normal", label: "Normal" },
                    { value: "patient", label: "Patient" },
                  ]}
                />
              </Row>
            </motion.div>
          )}
        </AnimatePresence>
        <Row label="Start with Windows">
          {auto !== null && (
            <Switch
              label="Start with Windows"
              checked={auto}
              onChange={(v) => {
                setAuto(v);
                void autostart.set(v);
              }}
            />
          )}
        </Row>
        <Row label="Shortcut" hint="Opens and closes the notch from anywhere">
          <span className="flex items-center gap-1 text-caption text-label-2">
            <Keyboard size={13} weight="bold" className="text-label-3" />
            {["Ctrl", "Alt", "Space"].map((k) => (
              <kbd key={k} className="rounded-[5px] bg-fill-2 px-1.5 py-0.5 font-sans text-caption">{k}</kbd>
            ))}
          </span>
        </Row>
      </Group>
      <Group title="Appearance">
        <Row label="Design" hint="Classic keeps the original look. Techno uses the new fonts.">
          <Segmented
            id="clock-design"
            size="sm"
            value={s.design}
            onChange={(design) => updateSettings({ design })}
            options={[
              { value: "classic", label: "Classic" },
              { value: "techno", label: "Techno" },
            ]}
          />
        </Row>
        <Row label="Clock">
          <Segmented
            id="clock-format"
            size="sm"
            value={s.units.clock}
            onChange={(clock) => updateSettings((p) => ({ units: { ...p.units, clock } }))}
            options={[
              { value: "24", label: "24 h" },
              { value: "12", label: "12 h" },
            ]}
          />
        </Row>
        <Row label="Show clock while music plays">
          <Switch
            label="Show clock while music plays"
            checked={s.clockWhileMusic}
            onChange={(clockWhileMusic) => updateSettings({ clockWhileMusic })}
          />
        </Row>
      </Group>
    </>
  );
}

function Media() {
  const s = settings.use();
  return (
    <Group title="Media">
      <Row label="Show lyrics (lrclib.net)">
        <Switch
          label="Show lyrics (lrclib.net)"
          checked={s.showLyrics}
          onChange={(showLyrics) => updateSettings({ showLyrics })}
        />
      </Row>
    </Group>
  );
}

/** Where and when the notch shows up. */
function Display() {
  const s = settings.use();
  const d = s.display;
  const focus = focusMode.use();
  const fpsError = fps.use().error;
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  useEffect(() => {
    void display.monitors().then(setMonitors);
  }, []);
  const label = (m: MonitorInfo, i: number) => `${m.primary ? "Main display" : `Display ${i + 1}`} · ${m.width}×${m.height}`;

  const visibilityHint: Record<typeof d.visibility, string> = {
    always: "Stays above every window, even in full screen",
    "hide-fullscreen": "Hides during games, videos and presentations",
    "slim-fullscreen": "Shrinks to a thin line during full-screen apps",
  };

  return (
    <>
      <Group title="Window" id="settings-display">
        <Row label="Visibility" hint={visibilityHint[d.visibility] ?? visibilityHint.always}>
          <Segmented
            id="display-visibility"
            size="sm"
            value={d.visibility}
            onChange={(visibility) => updateSettings((cur) => ({ display: { ...cur.display, visibility } }))}
            options={[
              { value: "always", label: "Always on top" },
              { value: "hide-fullscreen", label: "Full screen: hide" },
              { value: "slim-fullscreen", label: "Slim in full screen" },
            ]}
          />
        </Row>
        {monitors.length > 1 && (
          <Row label="Monitor">
            <Select
              width="w-52"
              value={d.monitor ?? monitors.find((m) => m.primary)?.name ?? monitors[0].name}
              onChange={(name) => updateSettings((cur) => ({ display: { ...cur.display, monitor: monitors.find((m) => m.name === name)?.primary ? null : name } }))}
              options={monitors.map((m, i) => ({ value: m.name, label: label(m, i) }))}
            />
          </Row>
        )}
        {d.offset !== 0 && (
          <Row label="Position" hint="Drag the notch (closed, or by its header) to move it">
            <Button onClick={() => updateSettings((cur) => ({ display: { ...cur.display, offset: 0 } }))}>
              <span className="flex items-center gap-1.5">
                <ArrowsInLineHorizontal size={13} weight="bold" /> Reset to center
              </span>
            </Button>
          </Row>
        )}
        <Row
          label="When closed"
          hint={
            d.idleStyle === "line"
              ? "Just a thin line – music etc. stay hidden, a finished timer still opens it"
              : "The notch shows music, timers and more"
          }
        >
          <Segmented
            id="idle-style"
            size="sm"
            value={d.idleStyle}
            onChange={(idleStyle) => updateSettings((cur) => ({ display: { ...cur.display, idleStyle } }))}
            options={[
              { value: "notch", label: "Notch" },
              { value: "line", label: "Line" },
            ]}
          />
        </Row>
      </Group>
      <Group title="Focus">
        <Row label="Focus mode" hint="Clicks pass through. Click the notch 3× quickly to toggle – or use the tray menu.">
          <Switch label="Focus mode" checked={focus} onChange={setFocusMode} />
        </Row>
        <Row
          label="Focus look"
          hint={d.focusStyle === "line" ? "Just a thin line at the edge, no music etc." : "Half transparent, music etc. stay visible"}
        >
          <Segmented
            id="focus-style"
            size="sm"
            value={d.focusStyle}
            onChange={(focusStyle) => updateSettings((cur) => ({ display: { ...cur.display, focusStyle } }))}
            options={[
              { value: "dim", label: "Transparent" },
              { value: "line", label: "Line" },
            ]}
          />
        </Row>
      </Group>
      <Group title="Gaming">
        <Row
          label="Gaming mode"
          hint="FPS and usage in the closed notch"
        >
          <Segmented
            id="gaming-mode"
            size="sm"
            value={s.gaming.mode}
            onChange={(mode) => updateSettings({ gaming: { mode } })}
            options={[
              { value: "off", label: "Off" },
              { value: "fullscreen", label: "In full screen" },
              { value: "on", label: "Always" },
            ]}
          />
        </Row>
        {fpsError === "no-admin" && <FpsUnlockRow />}
        {fpsError === "relogin" && (
          <Row label="Unlock FPS" hint="Done – sign out and back in once, then FPS work">
            <SignOut size={18} weight="bold" className="text-orange" />
          </Row>
        )}
      </Group>
      <Group title="Privacy">
        <Row label="Recording dots" hint="Green: microphone/camera in use · Red: screen is being recorded">
          <Switch label="Recording dots" checked={s.privacyDots} onChange={(privacyDots) => updateSettings({ privacyDots })} />
        </Row>
      </Group>
    </>
  );
}

/** Presentation mode: one switch, plus automatic while the screen is recorded or shared. */
function Presentation() {
  const { manual, auto } = settings.use().presentation;
  const presenting = usePresenting();
  const recording = privacy.use().screen;
  return (
    <Group title="Presentation mode" id="settings-presentation">
      <Row
        label="Presentation mode"
        hint={presenting && !manual ? "On – screen recording detected" : "Hides clipboard, balances and vault"}
      >
        <Switch label="Presentation mode" checked={presenting} onChange={togglePresentation} />
      </Row>
      <Row label="Auto-enable on screen recording" hint="Teams, Discord, OBS … – turns off again afterwards">
        <Switch
          label="Auto-enable on screen recording"
          checked={auto}
          onChange={(on) => updateSettings((cur) => ({ presentation: { ...cur.presentation, auto: on } }))}
        />
      </Row>
      {auto && recording && !presenting && (
        <Row label="Off for this recording" hint="Turns on again next time" />
      )}
    </Group>
  );
}

const discordStatus: Record<string, string> = {
  off: "Off – turn on the “Discord” tool",
  "no-config": "Client ID and secret missing",
  "no-client": "Discord isn't running",
  connecting: "Connecting …",
  authorizing: "Confirm in Discord",
  ready: "Connected",
  error: "Error",
};

/** Discord call: your own app in the developer portal (the only way Discord grants voice scopes). */
function Discord() {
  const s = settings.use();
  const state = discordState.use();
  const [id, setId] = useState(s.discord.clientId);
  const save = () => updateSettings({ discord: { clientId: id.trim() } });
  return (
    <Group title="Discord" id="settings-discord">
      <Row label="Status" hint={state.error ?? undefined}>
        <span className={`text-caption ${state.status === "ready" ? "text-green" : "text-label-2"}`}>{discordStatus[state.status] ?? state.status}</span>
      </Row>
      <Row label="Client ID">
        <div className="flex items-center gap-1.5">
          <TextField value={id} onChange={setId} onSubmit={save} placeholder="123456789012345678" width="w-40" />
          {id.trim() !== s.discord.clientId && <Button onClick={save}>Save</Button>}
        </div>
      </Row>
      <SecretRow name="discord.secret" label="Client secret" onSaved={reconnectDiscord} />
      <div className="px-3 py-2 text-caption text-label-3">
        discord.com/developers → New Application → OAuth2: copy the client ID and client secret, add http://localhost under Redirects and save. Discord asks once on the first connection.
      </div>
    </Group>
  );
}

const durations: { value: string; label: string }[] = [
  { value: "0", label: "1×" },
  { value: "5", label: "5 s" },
  { value: "15", label: "15 s" },
  { value: "30", label: "30 s" },
  { value: "-1", label: "Until stopped" },
];

/** Timer alarm: sound, volume, duration, with preview. */
function Alarm() {
  const a = settings.use().alarm;
  const [previewing, setPreviewing] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const set = (patch: Partial<typeof a>) => updateSettings((cur) => ({ alarm: { ...cur.alarm, ...patch } }));

  const preview = (next = a) => {
    window.clearTimeout(timer.current);
    playAlarm(next.sound, next.volume, 0);
    setPreviewing(true);
    timer.current = window.setTimeout(() => setPreviewing(false), 2500);
  };
  useEffect(() => () => stopAlarm(), []);

  return (
    <Group title="Timer alarm" id="settings-alarm">
      <Row label="Alarm sound">
        <div className="flex items-center gap-1.5">
          <button
            aria-label={previewing ? "Stop" : "Preview"}
            title={previewing ? "Stop" : "Preview"}
            onClick={() => {
              if (!previewing) return preview();
              stopAlarm();
              setPreviewing(false);
            }}
            className="pressable pressable-fill flex size-7 items-center justify-center rounded-full bg-fill-2 text-label"
          >
            {previewing ? <Stop size={11} weight="fill" /> : <Play size={11} weight="fill" />}
          </button>
          <Select
            width="w-36"
            value={a.sound}
            onChange={(sound) => {
              set({ sound });
              preview({ ...a, sound });
            }}
            options={alarmSounds}
          />
        </div>
      </Row>
      <Row label="Volume">
        <div className="flex w-52 items-center gap-2">
          <Slider label="Volume" value={Math.round(a.volume * 100)} min={5} max={100} step={5} onChange={(v) => set({ volume: v / 100 })} />
          <span className="tabular w-8 text-right text-caption text-label-2">{Math.round(a.volume * 100)}</span>
        </div>
      </Row>
      <Row label="Duration" hint="How long the alarm rings">
        <Segmented id="alarm-duration" size="sm" value={String(a.duration)} onChange={(v) => set({ duration: Number(v) as AlarmDuration })} options={durations} />
      </Row>
    </Group>
  );
}

/** AI usage: which plans are shown. Data comes from the signed-in apps. */
const usageSources: { id: UsageId | "grok"; hint: string; available: boolean }[] = [
  { id: "claude", hint: "Via your Claude Code sign-in", available: true },
  { id: "codex", hint: "Via your Codex CLI sign-in", available: true },
  { id: "gemini", hint: "Via your Gemini CLI sign-in", available: true },
  { id: "cursor", hint: "Via your Cursor app sign-in", available: true },
  { id: "grok", hint: "xAI offers no way to read plan limits", available: false },
];

function UsageProviders() {
  const usage = settings.use().usage;
  return (
    <Group title="AI usage" id="settings-usage">
      {usageSources.map((src) => (
        <Row
          key={src.id}
          label={
            <span className={`flex items-center gap-2 ${src.available ? "" : "text-label-3"}`}>
              <BrandLogo id={src.id} size={14} /> {brandName[src.id]}
            </span>
          }
          hint={src.hint}
        >
          {src.available ? (
            <Switch
              label={brandName[src.id]}
              checked={usage[src.id as UsageId]}
              onChange={(on) => updateSettings((cur) => ({ usage: { ...cur.usage, [src.id]: on } }))}
            />
          ) : (
            <span className="text-caption text-label-4">Not available</span>
          )}
        </Row>
      ))}
    </Group>
  );
}

/** FPS without admin: unlock once instead of running the notch as administrator every time. */
function FpsUnlockRow() {
  const [state, setState] = useState<"idle" | "busy" | "ok" | "relogin" | "cancelled" | "failed">("idle");
  const hint = {
    idle: "One Windows prompt, never needs admin rights again",
    busy: "Please confirm the Windows prompt …",
    ok: "Unlocked – FPS are running",
    relogin: "Done – sign out and back in once, then FPS work",
    cancelled: "Cancelled",
    failed: "Didn't work – start Akari Notch once as administrator",
  }[state];
  return (
    <Row label="Unlock FPS" hint={hint}>
      {state === "ok" || state === "relogin" ? (
        <CheckCircle size={18} weight="fill" className="text-green" />
      ) : (
        <Button
          disabled={state === "busy"}
          onClick={() => {
            setState("busy");
            void unlockFps().then(setState);
          }}
        >
          Unlock
        </Button>
      )}
    </Row>
  );
}

/** Weather location: automatic via IP or fixed, right here without opening the weather tool. */
function Weather() {
  const { weather: w, units } = settings.use();
  const [searching, setSearching] = useState(false);
  return (
    <Group title="Weather" id="settings-weather">
      <Row label="Location" hint={w?.auto ? "Approximate, from your IP address" : undefined}>
        <Segmented<"auto" | "manual">
          id="weather-mode"
          size="sm"
          value={!w || w.auto ? "auto" : "manual"}
          onChange={(m) => {
            if (m === "auto") {
              setSearching(false);
              void detectPlace(true);
            } else setSearching(true);
          }}
          options={[
            { value: "auto", label: "Automatic" },
            { value: "manual", label: "Manual" },
          ]}
        />
      </Row>
      <Row label="Unit">
        <Segmented
          id="temp-unit"
          size="sm"
          value={units.temp}
          onChange={(temp) => updateSettings((p) => ({ units: { ...p.units, temp } }))}
          options={[
            { value: "c", label: "°C" },
            { value: "f", label: "°F" },
          ]}
        />
      </Row>
      <Row label="City">
        <Button onClick={() => setSearching((v) => !v)}>{w?.name ?? "Detecting …"}</Button>
      </Row>
      <AnimatePresence initial={false}>
        {searching && (
          <motion.div initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }} transition={fade} className="overflow-hidden">
            <div className="p-2">
              <PlaceSearch compact canCancel onDone={() => setSearching(false)} />
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </Group>
  );
}

/** Show/hide tools and drag to reorder. At least one stays on. */
function Tools() {
  const s = settings.use();
  const enabledCount = s.tools.filter((x) => x.enabled).length;
  const [dragging, setDragging] = useState<string | null>(null);

  return (
    <Group title="Tools">
      <Reorder.Group
        as="div"
        axis="y"
        values={s.tools.map((x) => x.id)}
        onReorder={(ids: string[]) => updateSettings((cur) => ({ tools: ids.map((id) => cur.tools.find((x) => x.id === id)!) }))}
        className="divide-y divide-separator"
      >
        {s.tools.map((tool) => {
          const tab = tabs.find((x) => x.id === tool.id);
          if (!tab) return null;
          return (
            <Reorder.Item
              key={tool.id}
              value={tool.id}
              as="div"
              transition={springs.snappy}
              onDragStart={() => setDragging(tool.id)}
              onDragEnd={() => setDragging(null)}
              whileDrag={{ scale: 1.02 }}
              className={`group relative flex h-9 cursor-grab items-center gap-2.5 px-3 active:cursor-grabbing ${
                dragging === tool.id ? "z-10 rounded-[10px] bg-elevated shadow-[0_6px_18px_rgb(0_0_0/0.45)]" : ""
              }`}
            >
              <DotsSixVertical size={13} weight="bold" className="-ml-1 text-label-4 transition-colors group-hover:text-label-3" />
              <tab.icon size={15} weight="bold" className={tool.enabled ? "text-label-2" : "text-label-4"} />
              <span className={`flex-1 text-body select-none ${tool.enabled ? "text-label" : "text-label-3"}`}>{tab.label}</span>
              <div onPointerDown={(e) => e.stopPropagation()}>
                <Switch
                  label={tab.label}
                  checked={tool.enabled}
                  onChange={(enabled) => {
                    if (!enabled && enabledCount <= 1) return;
                    updateSettings((cur) => ({ tools: cur.tools.map((x) => (x.id === tool.id ? { ...x, enabled } : x)) }));
                  }}
                />
              </div>
            </Reorder.Item>
          );
        })}
      </Reorder.Group>
    </Group>
  );
}

/**
 * Field for a key. Stored values are never read back, it only shows
 * "saved ✓". Typing a new one overwrites it, saving empty deletes it.
 */
function SecretRow({ name, label, hint, onSaved }: { name: SecretName; label: string; hint?: string; onSaved?: () => void }) {
  const [stored, setStored] = useState(false);
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    setValue("");
    void secrets.has(name).then(setStored);
  }, [name]);

  const save = async () => {
    await secrets.set(name, value);
    setStored(!!value.trim());
    setValue("");
    setSaved(true);
    setTimeout(() => setSaved(false), 1400);
    onSaved?.();
  };

  return (
    <Row label={label} hint={hint}>
      <div className="flex items-center gap-1.5">
        <AnimatePresence>
          {(saved || (stored && !value)) && (
            <motion.span initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={fade}>
              <CheckCircle size={14} weight="fill" className="text-green" />
            </motion.span>
          )}
        </AnimatePresence>
        <TextField secret value={value} onChange={setValue} onSubmit={() => void save()} placeholder={stored ? "Saved" : "Paste"} width="w-40" />
        {(value || stored) && (
          <Button onClick={() => void save()} disabled={!value && !stored}>
            {value ? "Save" : "Delete"}
          </Button>
        )}
      </div>
    </Row>
  );
}
