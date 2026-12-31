<div align="center">

<img src="assets/beats.png" alt="Beats Logo" width="88" height="88" />

# Beats

**Your music, on your desk and in your pocket.**
*A fast, borderless, local-first lossless music player for Windows 11 and Android — powered by a shared native Rust audio core.*

[![Windows Release](https://img.shields.io/github/v/release/GreenDiary/Beats?filter=v*&sort=semver&display_name=tag&style=for-the-badge&color=1ED760&label=Windows&labelColor=121212)](https://greendiary.github.io/Beats/download/windows/)
[![Android Release](https://img.shields.io/github/v/release/GreenDiary/Beats?filter=android-v*&sort=semver&display_name=tag&style=for-the-badge&logo=android&logoColor=white&color=1ED760&label=Android&labelColor=121212)](https://greendiary.github.io/Beats/download/android/)
[![Built with Rust](https://img.shields.io/badge/Rust-Native%20Core-DEA584?style=for-the-badge&logo=rust&logoColor=white&labelColor=121212)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-FFFFFF?style=for-the-badge&labelColor=121212)](LICENSE)

[Official Website](https://greendiary.github.io/Beats/) · [Download Windows](https://greendiary.github.io/Beats/download/windows/) · [Download Android APK](https://greendiary.github.io/Beats/download/android/) · [Visual Tour](#-visual-tour) · [Features](#-feature-highlights) · [Architecture](ARCHITECTURE.md)

<br />

<img src="docs/assets/overview.webp" alt="Beats on Windows 11 and Android" width="100%" />

</div>

---

## Why Beats?

Beats brings audiophile-grade playback, real-time DSP, and a borderless AMOLED interface to your own local library — with **zero ads, zero telemetry, and zero Electron bloat**, powered by one shared native Rust core (`beats-core`) across desktop and mobile.

- **Featherweight Native Performance** — Native Rust on Windows (**15–20 MB idle RAM**, **55–60 MB active**, **~20 MB** binary) and a stripped native `arm64-v8a` Rust + Jetpack Compose APK (**~15 MB**) on Android.
- **Audiophile & Low-Latency Audio** — Lock-free `SpscAudioRing` feeding **Bit-Perfect WASAPI Exclusive** on Windows 11 and **Oboe / AAudio (Shared mode, 44.1/48 kHz)** on Android, with gapless playback, crossfade, and ReplayGain / Smart LUFS leveling.
- **One Equalizer, Two Devices** — Shared 10-band RBJ biquad parametric EQ with built-in presets, preamp, and bass boost on both Windows and Android.
- **Synced Lyrics Everywhere** — Embedded tags, `.lrc` sidecars, and cascading online lookup (`LRCLIB` → `Unison`) with tap/click-to-seek and full Indic, RTL, SEA, and Latin script support.

---

## 📸 Visual Tour

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/assets/windows.webp" alt="Beats for Windows 11 Listening Studio" width="100%" />
      <p align="center"><b>Windows 11 Listening Studio</b><br /><sub>WASAPI Exclusive playback, EBU R128 LUFS/DR telemetry, synced lyrics, and dynamic cover-art ambient glow.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/assets/android.webp" alt="Beats for Android AMOLED Experience" width="100%" />
      <p align="center"><b>Beats for Android (Jetpack Compose)</b><br /><sub>Borderless AMOLED UI, Liquid Glass navigation, swipeable cover art, and Media3 lock-screen &amp; Bluetooth integration.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/assets/eq.webp" alt="10-Band Parametric Equalizer Parity" width="100%" />
      <p align="center"><b>One Equalizer, Two Devices</b><br /><sub>Real-time 10-band RBJ biquad parametric EQ, curated presets, preamp, and bass boost across desktop and mobile.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/assets/library.webp" alt="Local Library & Smart Lists" width="100%" />
      <p align="center"><b>Fast Local Library &amp; Smart Lists</b><br /><sub>SQLite-indexed Songs, Albums, Artists, Folders, Playlists, and 8 auto-updated Smart Lists with LOSSLESS/HI-RES badges.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/assets/lyrics.webp" alt="Synced Lyrics & Loudness Telemetry" width="100%" />
      <p align="center"><b>Synced Lyrics That Keep Time</b><br /><sub>Click or tap any lyric line to seek instantly, backed by local `.lrc`/embedded tags and automatic LRCLIB + Unison lookup.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/assets/player.webp" alt="Android Cover-Art Ambient Glow Player" width="100%" />
      <p align="center"><b>Cover Art Sets the Mood</b><br /><sub>Dynamic palette extraction paints the Now Playing stage, paired with drag-and-drop Queue reordering and Sleep Timer.</sub></p>
    </td>
  </tr>
</table>

<div align="center">
  <img src="docs/assets/search.webp" alt="Instant Search Across Songs, Albums, Artists and Playlists" width="76%" />
  <p><b>Instant Global Search</b><br /><sub>Jump straight to any song, album, artist, or playlist in milliseconds.</sub></p>
  <br />
  <img src="docs/assets/catalog.webp" alt="Complete Beats Cross-Platform Showcase" width="100%" />
  <p><b>The Complete Cross-Platform Suite</b><br /><sub>Windows 11 and Android side by side.</sub></p>
</div>

---

## ✨ Feature Highlights

| Category | Windows 11 (`x64`) | Android 13–15+ (`arm64-v8a`) |
| :--- | :--- | :--- |
| **Audio Engine** | `symphonia` + `ffmpeg` fallback, **WASAPI Exclusive** & Shared, ITU-R BS.775 downmix | Shared Rust `beats-core` (`symphonia` + `opus-pure`) → **Oboe / AAudio** low-latency output |
| **DSP & Playback** | 10-band RBJ EQ (14 presets), preamp, bass boost, stereo width/balance/mono, soft limiter, ReplayGain / Smart LUFS, gapless, crossfade | 10-band RBJ EQ (13 presets + Reset Flat), preamp, bass boost, ReplayGain / Smart LUFS, gapless, crossfade, Doze-proof Sleep Timer |
| **Lyrics** | Embedded tags, `.lrc` sidecars, LRCLIB + Unison auto-fetch & interactive search modal, OpenType Indic/RTL/SEA shaping | Embedded tags, SAF `.lrc` sidecars, LRCLIB → Unison auto & manual fetch, tap-to-seek synced lyrics |
| **Library & Queue** | Dual-conn SQLite WAL, watched folders, 8 Smart Lists, custom playlists, drag-reorder Queue, Batch Tag Editor | SQLite library, SAF folder picker, 8 Smart Lists, custom playlists, long-press actions, drag-and-drop Queue |
| **OS Integration** | DWM rounded corners, Snap Layouts, taskbar controls, SMTC, global hotkeys, tray, `F11` fullscreen, silent self-updates | Media3 `MediaSessionService`, lock-screen seek bar, Bluetooth AVRCP, delayed call AudioFocus, in-app `android-v*` APK self-updater |
| **Streaming** | Built-in YouTube Music streaming, YouTube/Spotify playlist import, 3-worker offline downloader (`yt-dlp` + `ffmpeg`) | Local-first audiophile playback (zero background bloat) |

---

## 📦 Download & Installation

### Windows 11 (`x64`) — [Latest Windows Release](https://greendiary.github.io/Beats/download/windows/)

| Package | File | Best For |
| :--- | :--- | :--- |
| **Windows Installer** | `Beats-<version>-setup-x64.exe` | Standard Windows installation with Start Menu shortcuts and automatic updates. |
| **Single-File Portable** | `Beats-<version>-portable-x64.exe` | Zero-install — drop anywhere and run immediately. |
| **Portable Bundle** | `Beats-<version>-portable-x64.zip` | Portable executable with documentation and MIT license. |

> **Optional Windows Streaming & Rare Formats**: YouTube Music streaming and playlist import detect `yt-dlp.exe` (1-click download in **Settings → Streaming**) and `ffmpeg.exe` (`winget install Gyan.FFmpeg` for APE, WavPack, DSF/DSD, and WMA).

### Android 13–15+ (`arm64-v8a`) — [Latest Android Release](https://greendiary.github.io/Beats/download/android/)

| Package | File | Best For |
| :--- | :--- | :--- |
| **Signed Release APK** | `Beats-Android-<version>-arm64.apk` | Direct install on Android 13–15+ (`arm64-v8a`) with built-in in-app self-updates via **Settings → About → Check for Updates**. |

---

## ⌨️ Windows Keyboard Shortcuts

| Shortcut | Action | Shortcut | Action |
| :--- | :--- | :--- | :--- |
| `Space` | Play / Pause | `Ctrl + K` | Global Search |
| `Ctrl + Left` / `Right` | Previous / Next Track | `Ctrl + Q` | Toggle Queue Drawer |
| `Left` / `Right` (`Shift`) | Seek ±5s (±30s) | `Ctrl + L` | Toggle Synced Lyrics |
| `Ctrl + Up` / `Down` | Volume Up / Down | `Ctrl + D` | Toggle Favorite |
| `M` | Mute / Unmute | `Ctrl + E` | Open Tag Editor |
| `Ctrl + S` / `Ctrl + R` | Shuffle / Cycle Repeat | `F11` / `Ctrl + ,` | Fullscreen / Settings |

---

## 🏗️ Architecture & Building from Source

- **Desktop Architecture Reference**: [**ARCHITECTURE.md**](ARCHITECTURE.md)
- **Android Architecture & Module Map**: [**android/README.md**](android/README.md)

```powershell
# Build Beats for Windows 11 (requires Rust stable toolchain)
git clone https://github.com/GreenDiary/Beats.git
cd Beats
cargo build --release --target x86_64-pc-windows-msvc
```

---

## 📄 License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for details.
