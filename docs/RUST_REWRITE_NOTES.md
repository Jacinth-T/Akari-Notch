# Rust rewrite: where it stopped (Dec 2026)

Pure Rust (Win32 + D3D11 + Direct2D + DirectWrite + DirectComposition, no WebView2). Parked on branch rust-native, tag rust-native-final. main is the WebView build.

## Numbers
- Closed about 50 MB; Overview open about 80 MB; Media with lyrics 70-90 MB (WebView build: about 150 MB on Media).
- Settled private memory after tab visits about 108-121 MB; peak 240-255 MB walking Settings/Apps (suspect: shadow bitmap cache, MAX_NOTCH_SHADOWS = 24).

## Why parked
- Stutter and non-fluid animation outside notch open/close, even after vsync pacing, QPC dt and layout/brush caching. Likely structural: full-window redraw per frame, text layout and shadow cost.

## Known open items
- Tray icon missing when started via Start-Process / after an Explorer restart (no TaskbarCreated handling).
- Triple-click did not activate focus mode (HitZone.interactive never read); focus button left a stray tooltip.
- Refresh-rate pacing alternating 2/3 vsyncs on 144 Hz; wanted one steady rate (native on AC, divisor cap on battery).
- Overview volume should poll fast (about 200 ms); moon tile is Windows Do Not Disturb, relabel it.
- Text editing gaps: click-to-place caret, word navigation, horizontal scroll in single-line inputs, multi-line selection in Notes.
- Dead code: weather fetch_forecast/search_places/place_from_ip reported unused (check which weather path is live).
- Mixer freeze never reproduced by the agent; hardening done, my own freeze not re-tested.

## If I come back
1. Profile what is slow per frame (AKARI_PERF=1 log) before changing anything: whole-window redraw vs dirty regions, text layout cache hit rate, shadow cache.
2. Fix the items above in order. Keep one commit per fix.
