# Akari Notch

Windows never had a Dynamic Island. Now it does.

A Dynamic-Island-style notch for Windows. It sits at the top of your screen, stays out of the way until you need it, and opens on hover, click or **Ctrl + Alt + Space**.

Inside: an Apps launcher with fuzzy search and pinned apps, music controls with a live equalizer and per-app volume mixer, a secure vault for passwords and 2FA codes, live weather, your Discord call, your portfolio, an AI chat (Claude, ChatGPT and more) with local usage tracking, clipboard history, a file shelf, a file and unit converter, timers, to-dos and notes, live hardware stats with FPS for games, and privacy dots for mic, camera and screen recording.

Make it yours: reorder or hide any tool, move the notch, pick the monitor, hide it automatically in fullscreen apps, or triple-click it to fade it out when it's in the way. All of that in a single executable of a few megabytes, with smooth animations throughout.

## Features

### Windows and System

- **Apps**: Search, launch, and pin desktop applications and Windows Store packages with high-resolution extracted icons and fuzzy ranking.
- **Overview**: A compact control center showing time, weather, currently playing media, Windows focus mode, and a master volume slider.
- **Now Playing**: Controls anything with a Windows media session (Spotify, browser players, etc.) and displays album artwork, track title, progress bar, a per-app volume mixer, and a live equalizer driven by audio output.
- **Clipboard**: In-memory clipboard history of text, links, images, and files with previews and filters. Password managers are excluded, and nothing is written to disk.
- **Shelf**: Drag-and-drop file parking spot. Drop files onto the notch or press Ctrl + V to store, open, copy, or reveal them later.
- **Hardware**: Real-time CPU, RAM, GPU, VRAM, and ping monitoring with history recorded even while the notch is closed.
- **Gaming Mode**: Puts FPS, CPU, GPU, and RAM counters into the closed notch, either constantly or while fullscreen games are active (supports DirectX, OpenGL, and Vulkan via a one-time FPS unlock).
- **Privacy Dots**: Subtle status indicators that turn green when the microphone or camera is in use, and red during screen recording.

### Services

- **Ask**: AI chat supporting Claude, ChatGPT, OpenRouter, and custom OpenAI-compatible endpoints with streaming responses and configurable reasoning effort.
- **AI Usage**: Displays local subscription usage and rate limits for Claude Code, Codex CLI, Gemini CLI, and Cursor without requiring separate API keys.
- **Weather**: Current weather conditions and 7-day forecast powered by Open-Meteo with optional custom city selection.
- **Portfolio**: Connects to Trading 212 (read-only) to show profit/loss and history charts in live or demo mode.
- **Discord**: Displays active Discord voice call state, speaking participants, and quick mute/deafen/disconnect buttons.

### Local and Offline Tools

- **Timer**: Focus and break timers, custom durations, six alarm sounds, and an active countdown displayed in the closed notch.
- **To-dos & Notes**: Lightweight task checklists and scratchpad notes stored locally on your device.
- **Converter**: Offline converter for units, images (PNG, JPG, WebP, ICO, BMP, DDS), documents (PDF, DOCX, TXT, Markdown, HTML), spreadsheets (XLSX, CSV, JSON), and audio/video (via ffmpeg if installed).
- **Vault**: Local encrypted password manager and TOTP 2FA authenticator protected by a 4-digit PIN, Windows DPAPI, and optional Windows Hello biometric/PIN authentication.

## Using It

| Action | How |
| --- | --- |
| Open or close | Hover, click or **Ctrl + Alt + Space** (configurable in settings) |
| Switch tools | Toolbar at the bottom of the open notch |
| Settings | Gear icon at the end of the toolbar, or **Settings …** in the tray menu |
| Tray icon | Left click opens the notch; right click opens the context menu |
| Move the notch | Drag horizontally while closed or by the header; reset to center in settings |
| Focus mode | Triple-click the notch to make it transparent and click-through; triple-click again to restore |
| Add files | Drag onto the notch or paste with Ctrl + V |

## Privacy and Data

Akari Notch runs entirely locally:
- No accounts, no external tracking, and no analytics.
- Clipboard history is kept in memory only and never written to disk.
- Credentials and API keys are stored securely in Windows Credential Manager.
- Vault entries are encrypted with Windows DPAPI and optionally sealed with Windows Hello TPM hardware keys.
- Integrations communicate directly with their respective services only when configured.

## Development

Built with **Tauri 2, React 19, TypeScript, Motion, and Tailwind CSS 4**.

## Credits

Built on [L4-Notchbar](https://github.com/Linux5Real/L4-Windows-NotchBar) by Linux5Real, licensed under GPL-3.0.

### Prerequisites

- Node.js 22 or newer
- Rust (stable toolchain)
- Windows 10 or 11 with Visual Studio Build Tools (C++ workload) and Windows SDK

### Running and Building

```bash
npm install
npm run dev        # Run browser preview with mock desktop
npm run tauri dev  # Run the native desktop app (run from PowerShell)
npm run typecheck  # Run TypeScript type check
npm run i18n       # Verify translation strings
```

To build a standalone executable:

```bash
npx tauri build --no-bundle   # Output executable: src-tauri/target/release/notch.exe
```

> [!IMPORTANT]
> Always run Tauri commands from **PowerShell**. In Git Bash, `/usr/bin/link` shadows the MSVC linker and causes native compilation to fail.

## License

[GPL-3.0](LICENSE). You may use, study, change and share this project, also commercially, but any version you distribute must stay open source under the same license and keep the copyright notice.
