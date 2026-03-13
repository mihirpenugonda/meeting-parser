# Meet Detector

Native macOS meeting detection and parsing using the Accessibility API. No browser extensions, no injected scripts — just reads the AX tree of running applications to detect active meetings and extract real-time state.

## What it does

- **Detects Google Meet calls** across Chrome, Arc, Edge, Brave, and Safari
- **Extracts meeting data** without any browser extension:
  - Meeting title, URL, and code
  - Participant names (from video tiles or People panel)
  - Mic/camera on/off state
  - Screen sharing and presentation status
  - Captions state
  - User email
- **Tracks events** — joins, leaves, mic toggles, camera toggles, presentation start/stop
- **Captures screenshots** of the meeting window/presentation area at configurable intervals

## How it works

Uses macOS Accessibility APIs (`AXUIElementCreateApplication`, `AXUIElementCopyAttributeValue`) to walk the UI tree of browser processes. Each meeting platform exposes its UI state through the accessibility tree — participant names, button states, landmark regions — which we parse without touching the browser at all.

```
Tauri App (Rust)
├── Meeting Coordinator (poll, diff, emit events)
├── Swift Accessibility Bridge (FFI via @_cdecl)
│   ├── AX Tree Walker (recursive, depth-limited)
│   ├── Google Meet Scraper
│   │   ├── URL from address bar / AXURL attribute
│   │   ├── Participants from AXLandmarkMain video tiles
│   │   ├── Participants from People panel (AXList)
│   │   ├── Mic/Cam from Call Controls landmark buttons
│   │   └── Status text fallback parsing
│   └── Screenshot Capture (CGWindowListCreateImage)
└── React Frontend (live polling UI + event log)
```

## Tech Stack

- **Rust** — Tauri v2 backend, FFI bindings, state diffing, event system
- **Swift** — Accessibility bridge compiled as .o and linked via build.rs
- **React + TypeScript** — Frontend with live polling UI
- **macOS Accessibility API** — Core data source, no browser extensions needed

## Requirements

- macOS 14+
- Accessibility permission (prompted on first launch)
- Rust, pnpm, Xcode Command Line Tools

## Development

```bash
pnpm install
pnpm tauri dev
```

## Building

```bash
pnpm tauri build
```

Output: `src-tauri/target/release/bundle/macos/Meet Detector.app`

## Permissions

The app requires **Accessibility** permission to read the AX tree of other applications. You'll be prompted to grant this in System Settings → Privacy & Security → Accessibility on first launch.

For screenshot capture, **Screen Recording** permission may also be required.

## Supported Platforms

| Platform | Browser | Detection | Participants | Mic/Cam | Screenshots |
|----------|---------|-----------|--------------|---------|-------------|
| Google Meet | Chrome | Yes | Yes | Yes | Yes |
| Google Meet | Arc | Yes | Yes | Yes | Yes |
| Google Meet | Edge | Yes | Yes | Yes | Yes |
| Google Meet | Brave | Yes | Yes | Yes | Yes |
| Google Meet | Safari | Yes | Yes | Yes | Yes |

## Architecture Notes

- **1s polling** — AX tree is polled every second, diffed against previous state
- **Event system** — state changes emit typed events (participant_joined, mic_muted, etc.)
- **Video tile scraping** — extracts participant names from `AXLandmarkMain` even without the People panel open
- **Status text fallback** — parses announcement text ("Your camera is on") when button states aren't accessible
- **Safari support** — uses `AXURL`/`AXDocument` attributes instead of address bar for URL extraction
