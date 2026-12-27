<div align="center">

<img src="assets/beats.png" alt="Beats Logo" width="88" height="88" />

# Beats

**A fast, borderless, bit-perfect desktop music player for Windows 11 — built natively in Rust.**

[![Release](https://img.shields.io/github/v/release/GreenDiary/Beats?style=for-the-badge&color=1ED760&labelColor=121212)](https://github.com/GreenDiary/Beats/releases/latest)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0078D4?style=for-the-badge&labelColor=121212)](https://github.com/GreenDiary/Beats/releases/latest)
[![Android](https://img.shields.io/badge/Android%2013--15%2B-arm64--v8a-1ED760?style=for-the-badge&logo=android&logoColor=white&labelColor=121212)](android/README.md)
[![Built with Rust](https://img.shields.io/badge/Rust-Native-DEA584?style=for-the-badge&logo=rust&logoColor=white&labelColor=121212)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-FFFFFF?style=for-the-badge&labelColor=121212)](LICENSE)

[Official Website](https://greendiary.github.io/Beats/) · [Download v2.0.5](https://github.com/GreenDiary/Beats/releases/latest) · [Features](#-feature-highlights) · [Interface Tour](#-interface-tour) · [Shortcuts](#%EF%B8%8F-keyboard-shortcuts) · [Full Architecture Docs](ARCHITECTURE.md) · [Build from Source](#-building-from-source)

<br />

<img src="docs/screenshots/home.png" alt="Beats v2.0.5 Home Dashboard" width="100%" />

</div>

---

## Why Beats?

Beats combines a **modern, borderless tonal interface** with a **lock-free native Rust audio engine** — delivering bit-perfect WASAPI Exclusive playback, real-time EBU R128 loudness metering, synced lyrics, a 10-band parametric EQ, YouTube Music streaming, and batch tag editing at a fraction of the RAM and disk footprint of Electron-based players.

- **Featherweight Native Performance** — **15–20 MB idle RAM** (**55–60 MB active**), **~20 MB** packaged binary, virtualized song/album/artist/queue views, and a bounded 64-slot LIFO LRU artwork cache.
- **Glitch-Free Lock-Free Audio** — Wait-free 2.0 MB `SpscAudioRing` buffer, elevated OS audio thread priorities, Windows 11 EcoQoS (`ProcessPowerThrottling`) opt-out, true bit-perfect WASAPI Exclusive Mode, and constant volume across all codecs & surround channels (ITU-R BS.775 downmix).
- **Dynamic Cover-Art Ambient UI** — Floating `#121212` panels on a pure `#000000` canvas with a live top cross-fade gradient that smoothly adapts to the active track's artwork, collapsible icon sidebar, and crisp 24×24 procedural vector transport controls.
- **Native Windows 11 Integration** — DWM rounded corners, native Aero Snap, taskbar hover playback controls (`ITaskbarList3`), Windows SMTC media overlay with automatic temp-art cleanup, global media keys, system tray, zero-jitter `F11` fullscreen, and silent atomic GitHub auto-updates.

---

## ✨ Feature Highlights

| Category | Capabilities |
| :--- | :--- |
| **Bit-Perfect Audio & DSP** | Native `symphonia` decoding for **FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, Opus/WebM/MKV** (+ `ffmpeg` pipe fallback for APE, WavPack, DSF/DSD, WMA & streams). **WASAPI Exclusive Mode** with bit-perfect DSP bypass and Shared Mode fallback, gapless playback, crossfade, 10-band RBJ biquad parametric EQ (14 presets + custom), preamp, bass boost, stereo width, balance, mono, channel swap, soft limiter, and ReplayGain / Smart LUFS leveling. |
| **Signal Analyzer & Visuals** | Real-time L/R RMS & peak meters, **EBU R128 / ITU-R BS.1770 LUFS** (Momentary, Short-Term, Integrated), Dynamic Range (**DR**), live `LOSSLESS` / `HI-RES LOSSLESS` signal readout, and zero-allocation audio-reactive 3-bar green playing indicators. |
| **Synced Lyrics** | Reads embedded lyrics tags and `.lrc` sidecar files, auto-fetches synced lyrics via **LRCLIB**, interactive **Search online** modal with preview, click-to-seek lines, customizable font/alignment/offset, and native Windows OpenType shaping for **Indic** (Devanagari, Bengali, Gurmukhi, Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam, Sinhala, Meetei Mayek, Tibetan), **RTL** (Urdu, Arabic, Persian, Hebrew, Syriac, Thaana), **SEA** (Thai, Lao, Myanmar, Khmer), and **Latin** lyrics. |
| **Library & Smart Lists** | Dual-connection SQLite WAL database (`%APPDATA%\Beats\library.db`), watched folders with automatic background rescans, **8 Smart Lists** (*Recently Played, Most Played, Recently Added, Favorites, Never Played, Discovery Mix with instant autoplay, Lossless, Hi-Res*), M3U/M3U8 import & export, drag-and-drop Queue reordering, instant global search (`Ctrl+K`) with one-click exit back to your previous page, and reliable last-played track restoration after reboot/sleep. |
| **Batch Tag Editor** | Right-click track action card, header **Edit Tags** buttons, Album/Artist/Genre/Folder right-click, and `Ctrl+E`. Atomic temp-file writes, per-field dirty tracking (`<mixed>`), grouped Auto-Number with preview, non-blocking cancellable batches with Retry Failed, Title Case, Rename from Tags, and 1000×1000 cover art normalization. |
| **Streaming & Downloads** | Built-in **YouTube Music** search/streaming (queues full search results for seamless Next/Previous and auto-advance, with animated buffering ring and cancellable loads) and **YouTube / Spotify playlist import** via `yt-dlp` (+ `ffmpeg`), with 3-worker stall-protected offline downloads, cancel-all button, square cover art, automatic tagging, and stream-to-local replacement. |
| **Native Windows 11 Shell & Efficiency** | Custom rounded `28×28` titlebar controls with native **Windows 11 Snap Layouts** 6-grid flyout (`HTMAXBUTTON`), flicker-free async maximize/minimize/restore, zero-scramble responsive layouts across every snapped window size, **50-thumbnail** LRU art cache for smooth scrolling, HiDPI-trimmed shaped-lyrics cache (`24` entries), Windows 11 timer coalescing for laptop battery life, cold working-set trimming when minimized, and **zero compromise** on bit-perfect audio playback. |

---

## 📸 Interface Tour (`v2.0.5`)

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/songs.png" alt="Songs Library & Live Queue" width="100%" />
      <p align="center"><b>Songs Library &amp; Live Queue</b><br /><sub>Virtualized 1,200+ track list, instant filter &amp; sort pills, LOSSLESS/HI-RES badges, and live reactive playing bars.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/home-queue.png" alt="Home Dashboard with Live Queue & Ambient Glow" width="100%" />
      <p align="center"><b>Adaptive Ambient Glow &amp; Queue Drawer</b><br /><sub>Live 52-track Queue drawer alongside the collapsed icon sidebar and dynamic cover-art cross-fade background.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/now-playing.png" alt="Now Playing with Signal Analyzer & Synced Lyrics" width="100%" />
      <p align="center"><b>Now Playing · Signal Analyzer &amp; Synced Lyrics</b><br /><sub>Live L/R meters, EBU R128 LUFS/DR telemetry, Hi-Res Lossless readout, and click-to-seek synced lyrics with online search.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/fullscreen.png" alt="Immersive Fullscreen Now Playing" width="100%" />
      <p align="center"><b>Immersive Fullscreen (F11)</b><br /><sub>Zero-jitter, distraction-free borderless fullscreen playback with lyrics and live signal metering.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/equalizer.png" alt="10-Band Parametric Equalizer" width="100%" />
      <p align="center"><b>10-Band Parametric Equalizer</b><br /><sub>Real-time RBJ biquad frequency curve, 14 built-in presets, custom saves, preamp, bass boost, and smooth vertical sliders.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/audio-settings.png" alt="Audio Engine & WASAPI Exclusive Settings" width="100%" />
      <p align="center"><b>WASAPI Exclusive &amp; Audio Engine Settings</b><br /><sub>Bit-perfect DAC output toggle, gapless playback, crossfade, loudness leveling, soft limiter, and stereo shaping tools.</sub></p>
    </td>
  </tr>
</table>

<div align="center">
  <img src="docs/screenshots/shortcuts.png" alt="Keyboard Shortcuts Reference" width="82%" />
  <p><b>Built-In Keyboard Shortcuts Reference</b><br /><sub>Every playback, navigation, search, queue, tag editor, and fullscreen shortcut accessible right inside Settings.</sub></p>
</div>

---

## 📦 Download & Installation

Grab the latest Windows 11 (`x64`) release from the [**GitHub Releases**](https://github.com/GreenDiary/Beats/releases/latest) page:

| Package | File | Best For |
| :--- | :--- | :--- |
| **Windows Installer** | `Beats-2.0.5-setup-x64.exe` | Standard Windows installation with Start Menu / Desktop shortcuts and clean uninstaller. |
| **Single-File Portable** | `Beats-2.0.5-portable-x64.exe` | Zero-install — drop anywhere and run immediately. |
| **Portable Bundle** | `Beats-2.0.5-portable-x64.zip` | Portable executable bundled with documentation and MIT license. |

> **Optional Streaming Tools**: YouTube Music streaming, Spotify playlist import, and offline downloads automatically detect `yt-dlp.exe` and `ffmpeg.exe` on `PATH` or in `%APPDATA%\Beats\bin\`. You can download `yt-dlp.exe` in one click from **Settings → Streaming**, and install FFmpeg via `winget install Gyan.FFmpeg`.

---

## ⌨️ Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / Pause |
| `Ctrl + Left` / `Ctrl + Right` | Previous / Next Track |
| `Left` / `Right` (`Shift`) | Seek ±5s (±30s) |
| `Ctrl + Up` / `Ctrl + Down` | Volume Up / Down |
| `M` | Mute / Unmute |
| `Ctrl + S` / `Ctrl + R` | Toggle Shuffle / Cycle Repeat |
| `Ctrl + K` | Global Search |
| `Ctrl + Q` | Toggle Queue Drawer |
| `Ctrl + L` | Toggle Lyrics in Now Playing |
| `Ctrl + D` | Toggle Favorite |
| `Ctrl + E` | Open Tag Editor for Current Track |
| `F11` | Immersive Fullscreen Now Playing |
| `Ctrl + ,` | Open Settings |

---

## 🏗️ Architecture & Developer Documentation

```text
src/ (26 files · 14,479 LOC)
├── main.rs / config.rs / player.rs   # Bootstrap, atomic JSON config, queue/playback/session controller
├── audio/                            # Lock-free SpscAudioRing, WASAPI Exclusive & Shared, Symphonia + FFmpeg, 10-band RBJ DSP, EBU R128 analyzer
├── library/                          # Dual-conn SQLite WAL DB, watcher/scanner, self-healing Lofty tagger, LRCLIB lyrics, yt-dlp streaming & 3-worker downloader
├── platform/                         # Win32 DWM dark/rounded frame, Aero Snap, EcoQoS opt-out, ITaskbarList3, SMTC, hotkeys, tray, dual-mode updater
└── ui/                               # egui/eframe borderless shell, bounded 64-slot LIFO LRU art worker, tag editor, lyrics search, signal visuals
```

- **UI Framework**: `egui` / `eframe` (`glow` OpenGL backend)
- **Audio Engine**: `cpal`, `wasapi`, `rodio`, `symphonia`
- **Metadata & Storage**: `lofty`, `rusqlite` (bundled SQLite WAL)
- **Windows Integration**: `windows`, `windows-sys`, `souvlaki`, `tray-icon`, `global-hotkey`

> **For Future Contributors & Maintainers:** Read the exhaustive engineering reference in [**ARCHITECTURE.md**](ARCHITECTURE.md) — covering the complete 26-file function map, threading & lock-free concurrency invariants, WASAPI Exclusive bit-perfect signal chain, SQLite schema, Windows 11 APIs, onboarding workflows, and known pitfalls.

---

## 📱 Beats for Android (`Android 13–15+ · arm64-v8a`)

Beats also ships a native **Android** companion app powered by the exact same Rust `beats-core` audio engine via **UniFFI** and **Oboe / AAudio**, wrapped in a borderless **Jetpack Compose** AMOLED UI with Liquid Glass navigation.

| Layer | Technology & Details |
| :--- | :--- |
| **Audio Engine** | Shared Rust `beats-core` (`symphonia` + `opus-pure`) → lock-free `SpscAudioRing` → **Oboe / AAudio** low-latency output (`FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, Opus`). |
| **DSP & Playback** | 10-Band RBJ Biquad Parametric EQ, Preamp, Bass Boost, ReplayGain / Smart LUFS leveling, gapless playback, crossfade (0–12 s), coalesced zero-lag seeking, and Doze-proof Sleep Timer. |
| **OS & Media3** | Jetpack Media3 `MediaSessionService` with live notification/lock-screen seek bar, Bluetooth AVRCP & headset recovery, delayed AudioFocus for phone calls, and SAF sidecar cover art / `.lrc` lyrics. |
| **Targets & Security** | `minSdk 33` (Android 13) · `targetSdk 35` (Android 15) · `arm64-v8a` · `allowBackup=false`, HTTPS-only `network_security_config`, pinned GitHub Releases updater, and R8/ProGuard hardening. |

> Full Android module map, audio pipeline, and build instructions are documented in [**android/README.md**](android/README.md).

---

## 🛠️ Building from Source

Requires the [Rust stable toolchain](https://rustup.rs/) (`x86_64-pc-windows-msvc`):

```powershell
git clone https://github.com/GreenDiary/Beats.git
cd Beats
cargo build --release --target x86_64-pc-windows-msvc
```

The compiled executable will be at `target\x86_64-pc-windows-msvc\release\Beats.exe`.

---

## 📄 License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for details.
