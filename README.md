# AyahFloat

A lightweight Windows desktop Picture-in-Picture (PiP) Quranic subtitle overlay built with **Rust + Tauri v2 + React/TypeScript**.

AyahFloat captures audio exclusively from a chosen browser process (e.g. `chrome.exe`, `msedge.exe`, `firefox.exe`) via Windows WASAPI process loopback, transcribes 4-second rolling chunks locally using `whisper-rs`, and maps the transcript strictly as a search pointer against a verified local 6,236-ayah Tanzil-sourced Quran dataset (`src-tauri/resources/quran.json`). Raw Whisper output is never displayed to the user.

## Features
- **Transparent Always-On-Top Overlay**: Frameless, resizable, draggable when unlocked, and click-through when locked (`Ctrl+Shift+L` global shortcut or via Tray / Controls).
- **Per-App Browser Audio Capture**: Targets the root PID process tree of `chrome.exe`, `msedge.exe`, `firefox.exe`, etc. (or falls back to default system loopback), ignoring game/Discord audio.
- **16kHz Mono Resampling & VAD**: Uses `rubato` (`SincFixedIn`) + a 4s-chunk / 1s-overlap ring buffer with RMS energy gating.
- **Discovery & Tracking Recitation State Machine**: Locks onto any Ayah across all 6,236 Ayat, tracks `[A-1, A, A+1, A+2]` across Surah boundaries, and automatically reverts to Discovery after 3 consecutive misses (e.g. after seeking a video).
- **RTL Uthmani Typography**: Bundled `Amiri Quran` font with optional Sahih International English translation, font-size, and opacity controls.

## Prerequisites (Windows)
- Node.js 20+ and npm
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio 2022 with **Desktop development with C++** (provides MSVC & CMake)
- `libclang.dll` for `whisper-rs-sys` bindgen (install LLVM via `winget install LLVM.LLVM` or `pip install libclang`, and ensure `LIBCLANG_PATH` points to the directory containing `libclang.dll`; `scripts/dev.ps1` auto-detects both)

## Whisper Model Setup
AyahFloat resolves models from `%APPDATA%\com.ayahfloat.app\models\` in priority order:
1. `ggml-quran-base-q8_0.bin` (GGML conversion of `tarteel-ai/whisper-base-ar-quran`, ~82 MB)
2. `ggml-base-ar-quran.bin`
3. `ggml-base.bin` (fallback multilingual Whisper base)

You can either click **Download Tarteel Quran Whisper** directly inside the Controls window, or run:
```powershell
.\scripts\download-model.ps1 -Variant quran
```

## Development
```powershell
npm install
.\scripts\dev.ps1
```

## Shortcuts & Tray
- `Ctrl+Shift+L`: Toggle Click-Through Lock
- **System Tray Left-Click**: Open / Hide Controls window
- **System Tray Right-Click**: Open Controls, Toggle Lock, Show/Hide Overlay, Quit
