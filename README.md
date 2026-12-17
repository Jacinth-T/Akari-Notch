# Akari Notch

Akari Notch is a Windows desktop overlay that sits at the top edge of the screen and expands on hover, click, or `Ctrl + Alt + Space`. When closed, it displays the clock, live activity (timers, Discord calls, media playback, or gaming stats), and optional privacy indicators; when open, it houses 17 local and connected tools inside a single Tauri and WebView2 window.

## Screenshots

Closed notch showing the clock:

![Closed Akari Notch showing the clock](docs/screenshots/closed.png)

Now Playing with media controls and synced lyrics:

![Now Playing tab with playback controls and synced lyrics](docs/screenshots/media.png)

Apps launcher with search results and pinned apps:

![Apps tab searching installed applications](docs/screenshots/apps.png)

Launchpad grid for apps and shortcuts:

![Launchpad tab showing a grid of app tiles](docs/screenshots/launchpad.png)

Overview with clock, weather, active media, Focus toggle, and volume slider:

![Overview tab with time, weather, media, Focus, and volume controls](docs/screenshots/overview.png)

Clipboard history with image thumbnails and type filters:

![Clipboard tab showing copied image entries and filters](docs/screenshots/clipboard.png)

Settings view on the General page:

![Settings tab on the General configuration page](docs/screenshots/settings.png)

Techno design using Audiowide and Oxanium typography:

![Now Playing tab using the Techno design fonts](docs/screenshots/techno.png)

## Features

### Notch and display

- **Closed notch**: Displays the 24 h or 12 h clock, active live status (timer countdown, Discord call, Now Playing track and equalizer, or Gaming Mode stats), and optional recording dots (green for mic, camera, or an unmuted Discord call; red for screen recording).
- **Appearance and positioning**: Supports Classic (`Inter`) and Techno (`Oxanium` and `Audiowide`) typography, multi-monitor selection, horizontal drag repositioning, hover or click opening, and a slim-line idle look.
- **Display modes**: Includes Focus mode (triple-click the notch or toggle from the tray to dim or collapse to a click-through line), Presentation mode (manual toggle or auto-enabled during screen recording to hide clipboard previews, portfolio balances, and the vault), and fullscreen visibility options (always on top, hide in fullscreen, or slim line in fullscreen).

### Tools by tab

- **Overview**: Control center showing the current time and date, local weather summary, active live item (timer, Discord call, or media), Windows Focus / Do Not Disturb toggle, master volume slider, and presentation mode toggle.
- **Now Playing**: Controls Windows GSMTC media sessions (play/pause, previous, next, seek, and click artwork or title to open the source app) with album art, a live audio equalizer, a per-app volume mixer, and opt-in synced lyrics from LRCLIB with automatic Japanese romaji conversion.
- **Timer**: Focus and Break countdown timers with presets, custom minute entry (or scroll-wheel adjustment), six synthesized WebAudio alarm sounds, and a live countdown in the closed notch.
- **To-Dos**: Local task checklist supporting completion toggles and starred priority items.
- **Note**: Single local scratchpad note that auto-saves on edit and shows a word count.
- **Clipboard**: In-memory clipboard history (up to 40 entries, up to 8 images; never written to disk; skips password manager entries) with All, Text, Links, Images, and Files filters, image previews, and presentation-mode masking.
- **Shelf**: File parking spot storing up to 30 file references via drag-and-drop or `Ctrl + V` so you can open, copy, or reveal items in File Explorer later.
- **Ask**: Streaming AI chat for OpenRouter, OpenAI (ChatGPT), Anthropic (Claude), or custom OpenAI-compatible endpoints, with reasoning effort levels, quick actions on copied clipboard text (summarize, rephrase, translate), and session-only chat history.
- **Converter**: Offline converter for images (`png`, `jpg`, `webp`, `ico`, `bmp`, `dds`), documents (`pdf`, `docx`, `txt`, `md`, `html`; PDF output prints via headless Microsoft Edge), spreadsheets (`xlsx`, `csv`, `json`, `html`, `pdf`), audio/video (via `ffmpeg` if installed), and units (length, mass, temperature, volume, speed).
- **Portfolio**: Read-only Trading 212 portfolio view (Live or Demo) showing total value, cash, invested amount, open/realized P&L, positions, and 1D/7D/30D/All charts, masked during presentation mode.
- **AI Usage**: Reads local sign-in data to show plan usage and rate-limit windows for Claude Code, Codex CLI, Gemini CLI, and Cursor without separate API keys.
- **Weather**: Current conditions and 7-day forecast from Open-Meteo using automatic IP-based location or manual city search.
- **Hardware**: Live CPU, RAM, GPU load/VRAM, and ping (`1.1.1.1`) stats with 1-minute rolling charts; pairs with Gaming Mode to show FPS (via ETW after a one-time elevation unlock), CPU, GPU, and RAM in the closed notch.
- **Discord**: Connects to the desktop Discord client via local IPC RPC (using your own Discord developer app Client ID and secret) to show the active voice channel, speaking participants, and mute, deafen, and hang-up controls.
- **Vault**: Local encrypted password manager and TOTP 2FA authenticator stored in `vault.bin` using Windows DPAPI, a 4-digit PIN gate, optional Windows Hello sealing, 30-second clipboard auto-clear, and automatic locking on leave or presentation mode.
- **Apps**: Fuzzy-searches indexed Start Menu shortcuts (`.lnk`) and user-added `.exe`/`.lnk` apps, with pinned apps, recent launches, and extracted icons.
- **Launchpad**: Five-column tile grid for `.exe`, `.lnk`, and `http://`/`https://` shortcuts with drag-and-drop reordering, custom icons, edit/delete context menus, and Run as Administrator support for local targets.

## Keyboard and tray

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

**General**: Controls the open trigger (`Hover` or `Click`), hover delay (`Fast`, `Normal`, `Patient`), `Start with Windows`, displays the `Ctrl + Alt + Space` shortcut, and sets `Design` (`Classic` or `Techno`), `Clock` (`24 h` or `12 h`), and `Show clock while music plays`.

**Display**: Configures fullscreen visibility (`Always on top`, `Full screen: hide`, or `Slim in full screen`), monitor selection (when multiple monitors are connected), horizontal position reset, closed look (`Notch` or `Line`), Focus mode toggle and look (`Transparent` or `Line`), Gaming mode (`Off`, `In full screen`, or `Always`) with one-time FPS unlock, recording dots toggle, and Presentation mode (manual toggle and auto-enable on screen recording).

**Tools**: Lets you show, hide, and drag-reorder all 17 tools in the dock (at least one tool must remain enabled).

**Tool options**: Holds opt-in `Show lyrics (lrclib.net)` for Now Playing, Weather location (`Automatic` via IP or `Manual` city search) and unit (`°C` or `°F`), Timer alarm sound, volume, duration, and preview, and Vault security options (Windows Hello, PIN prompts for passwords and 2FA codes, PIN change, and vault reset).

**AI**: Configures the `Ask` provider (`OpenRouter`, `ChatGPT`, `Claude`, or `Custom` OpenAI-compatible base URL), API key, model ID, and reasoning effort (`Low`, `Medium`, `High`, `XHigh`), plus toggles for which local `AI Usage` providers to display (`Claude`, `ChatGPT`, `Gemini`, `Cursor`; `Grok` is marked unavailable).

**Connections**: Configures `Discord` local RPC (`Client ID`, `Client secret`, and connection status) and `Trading 212` (`Live` or `Demo` account, `API key`, and `API secret`).

## Privacy and network

Akari Notch has no user accounts, telemetry, or analytics. Clipboard history is kept in memory only, and offline tools (Timer, To-Dos, Note, Converter, Apps, Launchpad, Vault) make no network requests.

- **Secrets and vault**: API keys and Discord secrets are stored in Windows Credential Manager and read only by the Rust backend. Vault data is saved locally in `vault.bin`, encrypted with Windows DPAPI behind a 4-digit PIN and optionally sealed with AES-256-GCM using a Windows Hello TPM-backed signature.
- **Weather**: On startup when set to Automatic, and whenever Weather or Overview fetches data, the frontend queries `get.geojs.io` (with `ipwho.is` as fallback) for approximate IP location and `open-meteo.com` for forecasts and city search.
- **Lyrics**: Disabled by default. Only when `Show lyrics (lrclib.net)` is enabled, the Rust backend sends the current track's cleaned title, artist, and duration to `lrclib.net/api/search`.
- **Ask**: Only when you send a chat message, the Rust backend sends your prompt history and API key to the selected provider (`openrouter.ai`, `api.openai.com`, `api.anthropic.com`, or your custom base URL).
- **Portfolio**: Only when Trading 212 credentials are configured and the Portfolio tab is open, the Rust backend queries the Trading 212 API (Live or Demo, read-only).
- **AI Usage**: Only for enabled providers with local CLI or app sign-in credentials on disk, the Rust backend queries their usage endpoints (`api.anthropic.com`, `chatgpt.com`, Google Cloud Code Assist, or `cursor.com`).
- **Discord**: Only when enabled with a Client ID and secret, the Rust backend connects to the local Discord IPC pipe and exchanges OAuth tokens through `discord.com/api/oauth2/token`.
- **Hardware ping**: Only while the Hardware view or Gaming Mode is actively displayed, the Rust backend sends ICMP echo pings to `1.1.1.1`.
- **Updates**: There is no auto-update; update checks are disabled.

## Requirements and installing

Requirements to build and run from source:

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

## Known limitations

- Browser fullscreen (`F11`) is not detected as fullscreen.
- The slim line is not shown over exclusive fullscreen games.
- Task Manager can cover the notch.
- Store apps cannot be added to Launchpad.
- Lyrics depend on LRCLIB coverage and the media player's reported timing.
- Japanese romaji conversion is approximate: particles come out as `"ha"` and `"wo"`.

## License

GPL-3.0, see [LICENSE](LICENSE).

Author: [Jacinth-T](https://github.com/Jacinth-T)

## Credits

- Akari Notch is based on [L4-Windows-NotchBar](https://github.com/Linux5Real/L4-Windows-NotchBar) by Linux5Real (GPL-3.0). This project has been modified substantially.
- `kakasi` (GPL-3.0) for Japanese lyric romanization.
- [LRCLIB](https://lrclib.net) (`lrclib.net`) as the synced lyrics source.
- Bundled fonts Audiowide and Oxanium (SIL OFL 1.1, via `@fontsource/audiowide` and `@fontsource-variable/oxanium`), Inter Variable (`@fontsource-variable/inter`), and Phosphor Icons (`@phosphor-icons/react`).
