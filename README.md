<div align="center">

<img src="assets/beats.png" alt="Beats Logo" width="88" height="88" />

# Beats

**A fast, borderless, lossless-friendly desktop music player for Windows 11 — built natively in Rust.**

[![Release](https://img.shields.io/github/v/release/GreenDiary/Beats?style=for-the-badge&color=1ED760&labelColor=121212)](https://github.com/GreenDiary/Beats/releases/latest)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0078D4?style=for-the-badge&labelColor=121212)](https://github.com/GreenDiary/Beats/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-Native-DEA584?style=for-the-badge&logo=rust&logoColor=white&labelColor=121212)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-FFFFFF?style=for-the-badge&labelColor=121212)](LICENSE)

[Official Website](https://greendiary.github.io/Beats/) · [Download Latest Release](https://github.com/GreenDiary/Beats/releases/latest) · [Features](#-feature-highlights) · [Screenshots](#-interface-tour) · [Shortcuts](#%EF%B8%8F-keyboard-shortcuts) · [Architecture](ARCHITECTURE.md) · [Build from Source](#-building-from-source)

<br />

<img src="docs/screenshots/home.png" alt="Beats Home Dashboard" width="100%" />

</div>

---

## Why Beats?

Beats combines a **modern, borderless tonal interface** with a **lightweight native Rust audio stack** — delivering hi-res lossless playback, real-time EBU R128 loudness metering, synced lyrics, a 10-band parametric EQ, YouTube Music streaming, and batch tag editing at a fraction of the RAM and CPU footprint of Electron-based players.

- **Featherweight Native Performance** — Virtualized song, album, artist, and queue views with a bounded single-worker LRU artwork decoder keep idle RAM ultra-low and scrolling effortlessly smooth even across thousands of tracks.
- **Dynamic Cover-Art Ambient UI** — Floating `#121212` panels on a pure `#000000` canvas with a live top cross-fade gradient that smoothly adapts to the currently playing track's artwork.
- **Native Windows 11 Integration** — Standard Win11 rounded corners, native minimize/maximize/Aero Snap animations, taskbar hover playback controls (`ITaskbarList3`), Windows SMTC media overlay, global media keys, system tray, and zero-jitter borderless `F11` fullscreen.

---

## ✨ Feature Highlights

| Category | Capabilities |
| :--- | :--- |
| **Lossless Audio & DSP** | Native multi-format decoding (`symphonia`) for **FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, Opus/WebM/MKV** (+ `ffmpeg` pipe fallback for WMA, APE, WavPack, DSF & streams). Gapless playback, crossfade, 10-band RBJ biquad parametric EQ (14 presets + custom), preamp, bass boost, stereo width, balance, mono, channel swap, soft limiter, and ReplayGain / smart loudness leveling. |
| **Signal Analyzer & Visuals** | Real-time L/R RMS & peak meters, **EBU R128 / ITU-R BS.1770 LUFS** (Momentary, Short-Term, Integrated), Dynamic Range (**DR**), live Hi-Res / Lossless signal badge, and audio-reactive 3-bar green playing indicators across song lists and the Queue drawer. |
| **Synced Lyrics** | Reads embedded lyrics tags and `.lrc` sidecar files, auto-fetches synced lyrics via **LRCLIB**, includes an interactive online search & preview modal, click-to-seek lines, customizable font/alignment/offset, and one-click library-wide lyrics fetching. |
| **Library & Smart Lists** | Instant SQLite WAL database (`%APPDATA%\Beats\library.db`), watched folders with automatic background rescans, **8 Smart Lists** (*Recently Played, Most Played, Recently Added, Favorites, Never Played, Discovery, Lossless, Hi-Res*), M3U/M3U8 import & export, and instant search (`Ctrl+K`). |
| **Batch Tag Editor** | Edit Title, Artist, Album Artist, Album, Genre, Year, Track/Disc numbers, Composer, Comment, Lyrics, and Cover Art (drag-and-drop, clipboard paste, folder art, or 1000×1000 iTunes Search). Automatic magic-byte format detection and self-healing FLAC ID3v2-prefix repair. |
| **Streaming & Downloads** | Built-in **YouTube Music** search/streaming and **YouTube / Spotify playlist import** via external `yt-dlp` (+ `ffmpeg`), with one-click `yt-dlp.exe` setup, 3-worker download queue, automatic tagging + artwork, and stream-to-local replacement. |

---

## 📸 Interface Tour

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/songs.png" alt="Songs Library & Queue" width="100%" />
      <p align="center"><b>Songs Library &amp; Live Queue</b><br /><sub>Virtualized 1,200+ track list, instant filter &amp; sort pills, Lossless/Hi-Res badges, and live reactive playing bars.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/compact-sidebar.png" alt="Collapsed Sidebar & Dynamic Ambient Glow" width="100%" />
      <p align="center"><b>Collapsible Sidebar &amp; Adaptive Glow</b><br /><sub>Icon-only compact sidebar mode with hover tooltips and a top cross-fade gradient adapting to the active album art.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/albums.png" alt="Albums Grid" width="100%" />
      <p align="center"><b>Albums Grid</b><br /><sub>Smooth virtualized album artwork wall with zero CPU spikes while scrolling.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/artists.png" alt="Artists Directory" width="100%" />
      <p align="center"><b>Artists Directory</b><br /><sub>Circular artist portrait cards with album &amp; track counts and instant artist detail views.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/now-playing.png" alt="Now Playing with Signal Analyzer & Synced Lyrics" width="100%" />
      <p align="center"><b>Now Playing · Signal Analyzer &amp; Lyrics</b><br /><sub>Live L/R meters, EBU R128 LUFS/DR telemetry, Hi-Res Lossless readout, and click-to-seek synced lyrics.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/fullscreen.png" alt="Immersive Fullscreen Now Playing" width="100%" />
      <p align="center"><b>Immersive Fullscreen (F11)</b><br /><sub>Zero-jitter, distraction-free borderless fullscreen playback with lyrics and live signal metering.</sub></p>
    </td>
  </tr>
</table>

<div align="center">
  <img src="docs/screenshots/equalizer.png" alt="10-Band Parametric Equalizer" width="88%" />
  <p><b>10-Band Parametric Equalizer</b><br /><sub>Real-time frequency response curve, 14 built-in presets, custom preset saving, and smooth vertical band sliders.</sub></p>
</div>

---

## 📦 Download & Installation

Grab the latest Windows 11 (`x64`) release from the [**GitHub Releases**](https://github.com/GreenDiary/Beats/releases/latest) page:

| Package | File | Best For |
| :--- | :--- | :--- |
| **Windows Installer** | `Beats-1.2.0-setup-x64.exe` | Standard Windows installation with Start Menu / Desktop shortcuts and clean uninstaller. |
| **Single-File Portable** | `Beats-1.2.0-portable-x64.exe` | Zero-install — drop anywhere and run immediately. |
| **Portable Bundle** | `Beats-1.2.0-portable-x64.zip` | Portable executable bundled with documentation and MIT license. |

> **Optional Streaming Tools**: YouTube Music streaming, Spotify playlist import, and offline downloads automatically detect `yt-dlp.exe` and `ffmpeg.exe` on `PATH` or in `%APPDATA%\Beats\bin\`. You can download `yt-dlp.exe` in one click from **Settings → Streaming**, and install FFmpeg via `winget install Gyan.FFmpeg`.

---

## ⌨️ Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / Pause |
| `Ctrl + Right` / `Ctrl + Left` | Next / Previous Track |
| `Left` / `Right` | Seek −5s / +5s |
| `Up` / `Down` | Volume Up / Down |
| `M` | Mute / Unmute |
| `Ctrl + K` | Focus Global Search |
| `F11` | Toggle Borderless Fullscreen Now Playing |
| `Ctrl + M` | Toggle Mini Player |
| `Ctrl + Shift + M` | Toggle Compact Small Player |
| `Alt + Left` / `Alt + Right` | Navigate Back / Forward |

---

## 🏗️ Architecture & Tech Stack

```text
src/
├── audio/        # Symphonia decoder, Rodio/CPAL engine, 10-band RBJ biquad DSP, EBU R128 LUFS & 3-band analyzer
├── library/      # SQLite WAL DB, folder watcher/scanner, magic-byte Lofty tagger, LRCLIB lyrics, yt-dlp streaming
├── platform/     # Win32 DWM dark/rounded frame, WM_NCCALCSIZE/WM_NCHITTEST, ITaskbarList3, SMTC, hotkeys, tray
└── ui/           # egui/eframe borderless shell, bounded LRU art worker, tag editor, lyrics search, signal visuals
```

- **UI Framework**: `egui` / `eframe` (`glow` OpenGL backend)
- **Audio Engine**: `rodio`, `cpal`, `symphonia`
- **Metadata & Storage**: `lofty`, `rusqlite` (bundled SQLite WAL)
- **Windows Integration**: `windows-sys`, `souvlaki`, `tray-icon`, `global-hotkey`

> Read the full technical deep-dive in [**ARCHITECTURE.md**](ARCHITECTURE.md) for thread topology, DSP math, LRU artwork caching, SQLite schema, and Win32 integration details.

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
