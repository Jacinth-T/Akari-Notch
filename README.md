<div align="center">

# Akari Notch

**A sleek, spring-animated Windows desktop notch housing 17 local and connected tools at the top edge of your screen.**

Opens on hover, click, or `Ctrl + Alt + Space` · Windows 10/11 · Tauri & WebView2 · GPL-3.0

[Demos](#in-action) · [Features](#features) · [Tools](#tools-at-a-glance) · [Shortcuts & Tray](#keyboard-and-tray) · [Settings](#settings) · [Privacy](#privacy-and-network) · [Build](#requirements-and-installing)

<br />

<img src="docs/media/hero.gif" alt="Akari Notch opening from the closed clock to Overview, toggling Focus, adjusting volume, playing Is It Really You? by Loathe, and collapsing into the live activity pill" width="800" />

<sub>Closed clock → Overview (Focus & volume) → shared-artwork morph into Now Playing → live equalizer pill · <a href="docs/media/hero.webm">HD WebM video (0.73 MB)</a></sub>

</div>

---

Akari Notch sits quietly at the top edge of your screen inside a single Tauri + WebView2 window. When closed, it shows the clock, live activity (active timers, Discord voice calls, media playback, or Gaming Mode stats), and optional privacy dots. When opened, it morphs smoothly across 17 built-in utilities—no Electron bloat, no accounts, no telemetry.

## In Action

### Now Playing, Synced Lyrics & Per-App Mixer

Controls Windows GSMTC media sessions with dynamic album-art accents, a live audio equalizer, opt-in synced lyrics from LRCLIB (with automatic Japanese romaji conversion), hover-to-scrub progress, and an expandable per-app volume mixer that springs the notch taller on demand.

<p align="center">
  <img src="docs/media/media-lyrics-mixer.gif" alt="Now Playing showing Is It Really You? by Loathe with synced lyrics rolling between lines and expanding the per-app volume mixer" width="760" />
  <br />
  <sub><em>Is It Really You?</em> — Loathe · Synced lyrics roll, progress hover, and per-app mixer slider · <a href="docs/media/media-lyrics-mixer.webm">HD WebM video (0.88 MB)</a></sub>
</p>

### Live Activities in the Closed Notch

When collapsed, the notch automatically prioritizes your active session—transitioning seamlessly from the clock to Now Playing, an active Discord voice channel with live speaking indicators, or a Focus/Break timer countdown.

<p align="center">
  <img src="docs/media/live-activities.gif" alt="Closed notch transitioning between clock, Now Playing equalizer pill, Discord voice call with speaking indicators, and a live Focus timer countdown" width="780" />
  <br />
  <sub>Clock → music equalizer pill → Discord call (<em>Late Night Listening</em>) → live Focus countdown · <a href="docs/media/live-activities.webm">HD WebM video (0.58 MB)</a></sub>
</p>

### One Dock, Smooth Spring Morphs

Every tool declares its own ideal footprint, so switching tabs smoothly morphs the notch shape while keeping navigation effortless from the bottom dock or keyboard (`1`–`9`, `Left`/`Right`).

<p align="center">
  <img src="docs/media/tools-tour.gif" alt="Morphing tour through Clipboard filters, Trading 212 Portfolio chart ranges, Hardware live sparklines, AI Usage meters, 7-day Weather forecast, and Unit Converter" width="800" />
  <br />
  <sub>Clipboard → Portfolio (<code>1D</code>/<code>30D</code>) → Hardware sparklines → AI Usage → 7-day Weather → Converter (Files & Units) · <a href="docs/media/tools-tour.webm">HD WebM video (1.60 MB)</a></sub>
</p>

### Settings & Live Design Switching

Switch between **Classic** (`Inter`) and **Techno** (`Audiowide` + `Oxanium`) typography live, configure fullscreen visibility and monitors, and toggle or drag-reorder any of the 17 tools.

<p align="center">
  <img src="docs/media/design-settings.gif" alt="Settings toggling Design from Classic to Techno, previewing Display and Tools pages, and returning to Now Playing in Techno typography" width="800" />
  <br />
  <sub>Live Classic → Techno switch · Display & Tools pages · Now Playing in Techno fonts · <a href="docs/media/design-settings.webm">HD WebM video (0.86 MB)</a></sub>
</p>

## Features

### Notch & Display Modes

- **Closed notch**: Shows the 24 h or 12 h clock, active live status (timer countdown, Discord voice call, Now Playing track and equalizer, or Gaming Mode stats), and optional recording dots (green for mic, camera, or unmuted Discord call; red for screen recording).
- **Appearance & positioning**: Classic (`Inter`) and Techno (`Audiowide` + `Oxanium`) typography, multi-monitor picker, horizontal drag repositioning along the top edge, hover or click open triggers, and a slim-line idle look.
- **Focus mode**: Triple-click the notch (or toggle from Settings / system tray) to dim it or collapse it into a click-through line.
- **Presentation mode**: Toggle manually or auto-enable during screen recording to mask clipboard previews, portfolio balances, and the vault.
- **Fullscreen handling**: Choose between **Always on top**, **Full screen: hide**, or **Slim in full screen**.

## Tools at a Glance

| Group | Tool | What it does |
| --- | --- | --- |
| **Control & Media** | **Overview** | Control center with time and date, local weather summary, active live item, Windows Focus / Do Not Disturb toggle, master volume slider, and presentation mode toggle. |
| | **Now Playing** | Controls Windows GSMTC sessions (play/pause, previous, next, seek, click cover/title to open source app) with album art, live audio equalizer, per-app volume mixer, and opt-in synced LRCLIB lyrics with Japanese romaji conversion. |
| | **Discord** | Connects to desktop Discord via local IPC RPC (using your own Client ID and secret) to show the active voice channel, speaking participants, and mute, deafen, and hang-up controls. |
| **Productivity** | **Timer** | Focus and Break countdown timers with presets, custom minute entry (or scroll-wheel adjustment), six synthesized WebAudio alarm sounds, and a live countdown in the closed notch. |
| | **To-Dos** | Local task checklist supporting completion toggles and starred priority items. |
| | **Note** | Single local scratchpad that auto-saves on edit and shows a word count. |
| | **Clipboard** | In-memory clipboard history (up to 40 entries, up to 8 images; never written to disk; skips password manager entries) with All, Text, Links, Images, and Files filters, expandable image previews, and presentation-mode masking. |
| | **Shelf** | File parking spot storing up to 30 file references via drag-and-drop or `Ctrl + V` to open, copy, or reveal in File Explorer later. |
| | **Converter** | Offline converter for images (`png`, `jpg`, `webp`, `ico`, `bmp`, `dds`), documents (`pdf`, `docx`, `txt`, `md`, `html`; PDF prints via headless Edge), spreadsheets (`xlsx`, `csv`, `json`, `html`, `pdf`), audio/video (via `ffmpeg` if installed), and units (length, mass, temperature, volume, speed). |
| **System & Launch** | **Hardware** | Live CPU, RAM, GPU load/VRAM, and ping (`1.1.1.1`) stats with 1-minute rolling sparklines; pairs with Gaming Mode to display FPS (via ETW after a one-time elevation unlock), CPU, GPU, and RAM in the closed notch. |
| | **Apps** | Fuzzy-searches indexed Start Menu shortcuts (`.lnk`) and user-added `.exe`/`.lnk` apps, with pinned apps, recent launches, and extracted icons. |
| | **Launchpad** | Five-column tile grid for `.exe`, `.lnk`, and `http://`/`https://` shortcuts with drag-and-drop reordering, custom icons, edit/delete context menus, and Run as Administrator for local targets. |
| **AI, Info & Security** | **Ask** | Streaming AI chat for OpenRouter, OpenAI (ChatGPT), Anthropic (Claude), or custom OpenAI-compatible endpoints, with reasoning effort levels, quick actions on copied text (summarize, rephrase, translate), and session-only chat history. |
| | **AI Usage** | Reads local sign-in data to show plan usage and rate-limit windows for Claude Code, Codex CLI, Gemini CLI, and Cursor without separate API keys. |
| | **Portfolio** | Read-only Trading 212 view (Live or Demo) showing total value, cash, invested amount, open/realized P&L, positions, and `1D`/`7D`/`30D`/`All` charts, masked in presentation mode. |
| | **Weather** | Current conditions and 7-day forecast from Open-Meteo using automatic IP-based location or manual city search. |
| | **Vault** | Encrypted local password manager and TOTP 2FA authenticator stored in `vault.bin` with Windows DPAPI, a 4-digit PIN gate, optional Windows Hello sealing, 30-second clipboard auto-clear, and auto-lock on leave or presentation mode. |

## Keyboard and Tray

| Input | Action | Where it does not apply |
| --- | --- | --- |
| `Ctrl + Alt + Space` | Open or close the notch from anywhere | Fixed global shortcut; not user-remappable in Settings |
| `Esc` | Close the notch | Clears non-empty search in Apps or closes active forms/inputs first |
| `Alt + Left` / `Alt + Right` | Switch to previous or next enabled tool | Only when the notch is closed |
| `Left` / `Right` | Switch to previous or next enabled tool | Inside inputs, textareas, selects, sliders, editable elements, or the Apps, Timer, and Settings views |
| `1`–`9` | Jump to the 1st–9th enabled tool | While typing in an input or textarea, or when modifier keys are held |
| `ArrowUp` / `ArrowDown`, `Enter`, `Ctrl + P` | Select, launch, or pin/unpin an app | Only in the Apps view |
| `Ctrl + V` | Paste copied files or clipboard images | Only in Shelf or Converter |
| Triple-click notch | Toggle Focus mode | Disabled on interactive controls (buttons, inputs, sliders) |
| Drag closed notch or header | Move horizontally along the top edge | Disabled in Focus mode and on Launchpad tiles |

Left-clicking the system tray icon opens the notch. Right-clicking opens the tray menu:

- `Open Akari Notch` (`Ctrl+Alt+Space`)
- `Settings …`
- `Focus mode`
- `Start with Windows`
- `Quit Akari Notch`

## Settings

| Page | Controls |
| --- | --- |
| **General** | Open trigger (`Hover` or `Click`), hover delay (`Fast`, `Normal`, `Patient`), `Start with Windows`, global shortcut readout (`Ctrl + Alt + Space`), `Design` (`Classic` or `Techno`), `Clock` (`24 h` or `12 h`), and `Show clock while music plays`. |
| **Display** | Fullscreen visibility (`Always on top`, `Full screen: hide`, or `Slim in full screen`), monitor selection (when multiple monitors are connected), horizontal position reset, closed look (`Notch` or `Line`), Focus mode toggle and look (`Transparent` or `Line`), Gaming mode (`Off`, `In full screen`, or `Always`) with one-time FPS unlock, recording dots toggle, and Presentation mode (manual and auto-enable on screen recording). |
| **Tools** | Show, hide, and drag-reorder all 17 tools in the dock (at least one tool must remain enabled). |
| **Tool options** | Opt-in `Show lyrics (lrclib.net)`, Weather location (`Automatic` via IP or `Manual` city search) and unit (`°C` or `°F`), Timer alarm sound, volume, duration, and preview, plus Vault security options (Windows Hello, PIN prompts for passwords and 2FA codes, PIN change, and vault reset). |
| **AI** | `Ask` provider (`OpenRouter`, `ChatGPT`, `Claude`, or `Custom` OpenAI-compatible base URL), API key, model ID, reasoning effort (`Low`, `Medium`, `High`, `XHigh`), and toggles for local `AI Usage` providers (`Claude`, `ChatGPT`, `Gemini`, `Cursor`; `Grok` is marked unavailable). |
| **Connections** | `Discord` local RPC (`Client ID`, `Client secret`, connection status) and `Trading 212` (`Live` or `Demo` account, `API key`, `API secret`). |

## Privacy and Network

Akari Notch has **no user accounts, telemetry, or analytics**. Clipboard history lives strictly in memory, and offline tools (Timer, To-Dos, Note, Converter, Apps, Launchpad, Vault) make zero network requests.

- **Secrets & vault**: API keys and Discord secrets are stored in Windows Credential Manager and read only by the Rust backend. Vault data is saved locally in `vault.bin`, encrypted with Windows DPAPI behind a 4-digit PIN and optionally sealed with AES-256-GCM using a Windows Hello TPM-backed signature.
- **Weather**: On startup when set to Automatic, and when Weather or Overview refreshes, queries `get.geojs.io` (with `ipwho.is` as fallback) for approximate IP location and `open-meteo.com` for forecasts and city search.
- **Lyrics**: Disabled by default. Only when `Show lyrics (lrclib.net)` is enabled, the Rust backend sends the cleaned track title, artist, and duration to `lrclib.net/api/search`.
- **Ask**: Only when you send a chat message, sends prompt history and API key from the Rust backend to the selected provider (`openrouter.ai`, `api.openai.com`, `api.anthropic.com`, or your custom base URL).
- **Portfolio**: Only when Trading 212 credentials are configured and the Portfolio tab is open, queries the Trading 212 API (Live or Demo, read-only).
- **AI Usage**: Only for enabled providers with local CLI or app sign-in credentials on disk, queries their usage endpoints (`api.anthropic.com`, `chatgpt.com`, Google Cloud Code Assist, or `cursor.com`).
- **Discord**: Only when enabled with a Client ID and secret, connects to the local Discord IPC pipe and exchanges OAuth tokens via `discord.com/api/oauth2/token`.
- **Hardware ping**: Only while Hardware or Gaming Mode is actively displayed, sends ICMP echo pings to `1.1.1.1`.
- **Updates**: There is no auto-update; update checks are disabled.

## Requirements and Installing

To build and run from source:

- Windows 11 (or Windows 10 1903+) with Microsoft Edge WebView2 Runtime
- Node.js
- Rust (stable toolchain)
- Visual Studio Build Tools (Desktop development with C++ workload and Windows SDK)
- Optional: `ffmpeg` on `PATH` (or default winget install locations) for audio/video conversion in Converter

Run Tauri commands from **PowerShell** (in Git Bash, `/usr/bin/link` shadows the MSVC linker):

```powershell
npm install
npm run dev                  # Browser preview with mock desktop
npm run tauri dev            # Native desktop app
npm run typecheck            # TypeScript type check
npm run build                # Build frontend bundle
npm run tauri build          # Build per-user NSIS installer
npx tauri build --no-bundle  # Standalone executable: src-tauri/target/release/notch.exe
```

The NSIS installer uses `currentUser` install mode and is unsigned, so Windows SmartScreen will show a warning on first run. There is no auto-update.

<details>
<summary><strong>Additional static screenshots</strong></summary>

<br />

| Closed | Overview | Now Playing | Techno |
| --- | --- | --- | --- |
| ![Closed](docs/screenshots/closed.png) | ![Overview](docs/screenshots/overview.png) | ![Now Playing](docs/screenshots/media.png) | ![Techno](docs/screenshots/techno.png) |

| Apps | Launchpad | Clipboard | Settings |
| --- | --- | --- | --- |
| ![Apps](docs/screenshots/apps.png) | ![Launchpad](docs/screenshots/launchpad.png) | ![Clipboard](docs/screenshots/clipboard.png) | ![Settings](docs/screenshots/settings.png) |

</details>

## Known Limitations

- Browser fullscreen (`F11`) is not detected as fullscreen.
- The slim line is not shown over exclusive fullscreen games.
- Task Manager can cover the notch.
- Store apps cannot be added to Launchpad.
- Lyrics depend on LRCLIB coverage and the media player's reported timing.
- Japanese romaji conversion is approximate: particles come out as `"ha"` and `"wo"`.

## License & Credits

GPL-3.0 — see [LICENSE](LICENSE). Author: [Jacinth-T](https://github.com/Jacinth-T).

- Based on [L4-Windows-NotchBar](https://github.com/Linux5Real/L4-Windows-NotchBar) by Linux5Real (GPL-3.0). This project has been modified substantially.
- `kakasi` (GPL-3.0) for Japanese lyric romanization.
- [LRCLIB](https://lrclib.net) (`lrclib.net`) as the synced lyrics source.
- Bundled fonts Audiowide and Oxanium (SIL OFL 1.1, via `@fontsource/audiowide` and `@fontsource-variable/oxanium`), Inter Variable (`@fontsource-variable/inter`), and Phosphor Icons (`@phosphor-icons/react`).

<sub>Note: The animated demos above were recorded from the app's browser showcase mode (<code>npm run dev</code> / <code>?showcase</code>) with custom demo artwork and wallpaper so no app source files needed modification.</sub>
