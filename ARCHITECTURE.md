# Beats — Engineering Architecture & Developer Reference (`v2.0.12`)

> **Target Platform:** Windows 11 (`x86_64-pc-windows-msvc`) · **Language:** Rust (Edition 2021) · **Codebase:** 36 Rust files (incl. `build.rs`) · ~21,300 LOC · **Stable Release:** `v2.0.12`  
> **Repository:** [`github.com/GreenDiary/Beats`](https://github.com/GreenDiary/Beats) · **Website:** [`greendiary.github.io/Beats`](https://greendiary.github.io/Beats/)

This document is the canonical engineering blueprint for **Beats**. It documents every architectural layer, source file, function location, concurrency invariant, audio/DSP pipeline stage, database table, Windows 11 API integration, developer workflow, and real-world pitfall discovered while building and stabilizing Beats through `v2.0.12`.

---

## Table of Contents

1. [Executive Summary & Design Philosophy](#1-executive-summary--design-philosophy)
2. [Repository & Source Tree Map](#2-repository--source-tree-map)
3. [High-Level System Architecture](#3-high-level-system-architecture)
4. [Threading, Concurrency & Synchronization Model](#4-threading-concurrency--synchronization-model)
5. [Audio Engine & Bit-Perfect Signal Chain](#5-audio-engine--bit-perfect-signal-chain)
6. [Library, Dual-Connection SQLite WAL & Metadata Pipeline](#6-library-dual-connection-sqlite-wal--metadata-pipeline)
7. [UI Architecture, Rendering & Design System](#7-ui-architecture-rendering--design-system)
8. [Windows 11 Native OS Integration & Auto-Updater](#8-windows-11-native-os-integration--auto-updater)
9. [Complete Module-by-Module Function Reference](#9-complete-module-by-module-function-reference)
10. [Developer Onboarding & Step-by-Step Workflows](#10-developer-onboarding--step-by-step-workflows)
11. [Probable Problems, Pitfalls & Battle-Tested Solutions](#11-probable-problems-pitfalls--battle-tested-solutions)
12. [Special Engineering Considerations & Future Roadmap](#12-special-engineering-considerations--future-roadmap)

---

## 1. Executive Summary & Design Philosophy

Beats is engineered around four strict invariants that separate it from Electron/Chromium desktop players:

| Engineering Pillar | Concrete Target / Implementation in `v1.5.15` |
| :--- | :--- |
| **Ultra-Low Memory Footprint** | **15–20 MB idle RAM** / **55–60 MB active RAM**, **~20 MB** stripped LTO binary (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`). |
| **Glitch-Free Real-Time Audio** | Wait-free, lock-free **SPSC ring buffer** (`SpscAudioRing`, 262,144 stereo frames = 2.0 MB fixed allocation), elevated OS thread priorities, and Windows 11 EcoQoS (`ProcessPowerThrottling`) opt-out so minimized playback never stutters. |
| **Bit-Perfect & Constant Volume** | True **WASAPI Exclusive Mode** bypasses the Windows mixer, EQ, DSP, leveling, and crossfade. In Shared Mode, volume remains strictly constant across all codecs/channel counts via ITU-R BS.775 stereo downmixing and neutral defaults (`limiter = false`, `leveling = "off"`). |
| **Zero-Friction Native Shell** | Custom borderless Win32 chrome with native Windows 11 rounded corners, Aero Snap, `ITaskbarList3` hover controls, SMTC lock-screen/media overlay, global hotkeys, system tray, and zero-jitter `F11` fullscreen. |

---

## 2. Repository & Source Tree Map

```text
Beats/
├── Cargo.toml                     # Crate manifest, Windows-only deps, release LTO profile
├── build.rs                       # Embeds assets/beats.ico & Win32 version info via winresource
├── README.md                      # Project showcase, feature overview, screenshots, quickstart
├── ARCHITECTURE.md                # This engineering handbook
├── LICENSE                        # MIT License
├── .github/workflows/build.yml    # GitHub Actions CI: build, test, Inno Setup, portable exe/zip, Release
├── installer/Beats.iss            # Inno Setup installer script (Start Menu, Desktop shortcut, uninstaller)
├── assets/
│   ├── beats.ico                  # Multi-resolution Win32 executable & tray icon (118 KB)
│   ├── beats.png                  # App icon / About artwork (52 KB)
│   └── sidebar_icons.png          # 18-icon monochrome raster sprite sheet for sidebar items (8 KB)
├── docs/                          # GitHub Pages static showcase website (zero-dependency HTML/CSS/JS)
│   ├── index.html                 # Interactive landing page, hero stage, codec guide, download cards
│   ├── styles.css                 # Pure black #000000 / #121212 tonal design system stylesheet
│   ├── app.js                     # Stage switcher, ambient glow, codec filters, lightbox, GitHub API hydration
│   ├── beats.png                  # Favicon & navbar logo
│   └── screenshots/               # 8 canonical v1.5.3 screenshots (home, songs, home-queue, now-playing, fullscreen, equalizer, audio-settings, shortcuts)
└── src/                           # 26 Rust source files · 19,248 lines of code
    ├── main.rs               (52) # Single-instance bootstrap, Win32 init, eframe launch
    ├── config.rs            (236) # Persistent JSON settings (%APPDATA%\Beats\config.json)
    ├── player.rs            (516) # Playback controller, queue, shuffle/repeat, sleep timer, session restore
    ├── audio/                     # Real-time audio decoding, ring buffer, DSP, WASAPI, telemetry
    │   ├── mod.rs             (5) # Module exports
    │   ├── engine.rs       (1240) # Lock-free SpscAudioRing, decoder thread, cpal Shared Mode, gapless/crossfade
    │   ├── wasapi_exclusive.rs(498)# Event-driven WASAPI Exclusive Mode DAC output & Shared fallback
    │   ├── decoder.rs       (636) # Symphonia native decoder + ffmpeg/ffprobe pipe + ITU-R BS.775 downmix
    │   ├── dsp.rs           (453) # 10-band RBJ biquad EQ, 14 presets, preamp, bass boost, stereo, limiter
    │   └── analyzer.rs      (339) # EBU R128 / ITU-R BS.1770 LUFS, Peak/RMS, DR, 3-bar reactive levels
    ├── library/                   # Storage, indexing, metadata, lyrics, online streaming & downloads
    │   ├── mod.rs             (6) # Module exports
    │   ├── db.rs            (864) # Dual-connection SQLite WAL DB, schema migrations, 8 Smart Lists, FTS/search
    │   ├── scanner.rs       (189) # Walkdir recursive scanner + notify live filesystem watcher
    │   ├── tags.rs          (491) # Magic-byte Lofty tag reader/writer + self-healing FLAC ID3v2 repair
    │   ├── lyrics.rs        (455) # Embedded / .lrc / SQLite cache / LRCLIB API + library batch fetcher
    │   ├── streaming.rs     (770) # yt-dlp YouTube Music search, stream URL resolver, Spotify/YT playlist import
    │   └── downloader.rs    (299) # 3-worker offline download queue, auto-tagging, stream-to-local swap
    ├── platform/                  # Windows 11 OS shell & self-updating mechanism
    │   ├── mod.rs             (2) # Module exports
    │   ├── windows.rs      (1237) # DWM chrome, Aero Snap, EcoQoS opt-out, ITaskbarList3, SMTC, tray, hotkeys
    │   └── updater.rs       (419) # GitHub Releases checker & dual-mode silent atomic updater
    └── ui/                        # Immediate-mode OpenGL (egui/eframe) interface
        ├── mod.rs             (6) # Module exports
        ├── app.rs          (3442) # BeatsApp root state, all pages, player bar, queue drawer, navigation
        ├── style.rs         (923) # Palette, typography, custom sliders, chips, pills, vector transport icons
        ├── visuals.rs       (324) # Signal Analyzer card, EQ response curve, reactive 3-bar playing icon
        ├── art.rs           (328) # Bounded 96-slot LIFO LRU artwork decoder + ambient color extractor
        ├── tageditor.rs     (554) # Batch Tag Editor modal + 1000x1000 iTunes cover art search
        └── lyrics_search.rs (195) # Interactive LRCLIB search & preview modal
```

---

## 3. High-Level System Architecture

Beats follows a **strict 5-layer unidirectional architecture**. The UI never touches raw audio hardware or blocking disk I/O directly; every heavy or real-time subsystem is isolated behind typed message channels or lock-free atomics.

```mermaid
flowchart TB
    subgraph UI["Layer 1: Immediate-Mode UI (Main Thread · egui/eframe + glow OpenGL)"]
        APP["ui/app.rs (BeatsApp Shell, Pages, Queue, Shortcuts)"]
        STYLE["ui/style.rs & ui/visuals.rs (Sliders, Vector Icons, Meters)"]
        MODALS["ui/tageditor.rs & ui/lyrics_search.rs"]
        ART["ui/art.rs (Bounded 96-Slot LRU Art Worker)"]
    end

    subgraph CTRL["Layer 2: Playback & State Orchestration"]
        PLAYER["player.rs (Queue, Shuffle/Repeat, Sleep Timer, Session Persistence)"]
        CFG["config.rs (Atomic JSON Settings)"]
    end

    subgraph AUDIO["Layer 3: Real-Time Audio Pipeline (Lock-Free)"]
        DEC["audio/decoder.rs (Symphonia + FFmpeg Pipe · ABOVE_NORMAL)"]
        RING["audio/engine.rs :: SpscAudioRing (2.0 MB Wait-Free Ring)"]
        DSP["audio/dsp.rs (10-Band RBJ EQ, Stereo, Limiter — Bypassed in Exclusive)"]
        ANA["audio/analyzer.rs (EBU R128 LUFS, Peak/RMS, DR)"]
        SHARED["cpal WASAPI Shared Callback (HIGHEST)"]
        EXCL["audio/wasapi_exclusive.rs (Event-Driven Bit-Perfect DAC · HIGHEST)"]
    end

    subgraph LIB["Layer 4: Library, Metadata & Online Services"]
        DB["library/db.rs (Dual-Conn SQLite WAL: write_conn + query_only read_conn)"]
        SCAN["library/scanner.rs & library/tags.rs (Watcher + Magic-Byte Lofty)"]
        LYR["library/lyrics.rs (Embedded / .lrc / LRCLIB)"]
        STRM["library/streaming.rs & library/downloader.rs (yt-dlp + 3-Worker Queue)"]
    end

    subgraph OS["Layer 5: Windows 11 Native Platform"]
        WIN["platform/windows.rs (DWM Chrome, Aero Snap, EcoQoS, SMTC, ITaskbarList3, Tray, Hotkeys)"]
        UPD["platform/updater.rs (GitHub Releases Dual-Mode Atomic Updater)"]
    end

    APP --> PLAYER
    APP --> CFG
    APP <--> ART
    APP <--> DB
    APP <--> MODALS
    PLAYER --> DEC
    DEC --> RING
    RING --> DSP --> ANA
    ANA --> SHARED
    RING -. "Bit-Perfect Bypass" .-> EXCL
    ANA -. "Lock-Free Snapshots" .-> STYLE
    SCAN --> DB
    LYR --> DB
    STRM --> DB
    WIN <--> APP
    UPD --> APP
```

---

## 4. Threading, Concurrency & Synchronization Model

A primary goal of Beats is **zero UI jank and zero audio dropouts** even when minimized, scanning thousands of tracks, or downloading playlists. Every thread has an explicit responsibility and bounded resource usage:

| Thread | Spawned By | OS Priority | Communication / Sync Primitive | Responsibility |
| :--- | :--- | :--- | :--- | :--- |
| **Main / UI Thread** | `main.rs` (`eframe::run_native`) | Normal | Reads `Arc<Atomic*>` snapshots, polls `mpsc::Receiver` | Renders `egui` UI at adaptive cadence (2–60 fps), handles Win32 window subclass messages, dispatches commands. |
| **Audio Render Callback** | `cpal` (Shared) or `wasapi_exclusive.rs` (Exclusive) | **`THREAD_PRIORITY_HIGHEST`** | **Wait-free `SpscAudioRing` consumer** (zero mutexes, zero heap allocations) | Drains stereo `f32` frames from ring buffer to DAC, applies DSP/volume (Shared) or raw bit-perfect PCM (Exclusive), feeds analyzer atomics. |
| **Audio Decoder Thread** | `audio/engine.rs` | **`THREAD_PRIORITY_ABOVE_NORMAL`** | **Wait-free `SpscAudioRing` producer** + `mpsc::Receiver<AudioCmd>` | Decodes Symphonia / FFmpeg packets, downmixes surround to stereo, pre-buffers next gapless track, handles seeks & flushes. |
| **Artwork Worker (×1)** | `ui/art.rs` | Background | LIFO bounded request stack + `mpsc::Sender<DecodedArt>` | Decodes/resizes thumbnails to `128×128` RGBA (max 96 cached) + 1 hero texture; LIFO ensures visible scroll items load first while scrolled-past requests are dropped. |
| **Library Scanner / Watcher** | `library/scanner.rs` | Background | `notify` channel + `db.write_conn` | Recursively walks watched folders, extracts Lofty tags, upserts into SQLite WAL in batched transactions. |
| **Download Workers (×3)** | `library/downloader.rs` | Background | Shared `Arc<Mutex<VecDeque<DownloadJob>>>` | Runs up to 3 concurrent `yt-dlp` + `ffmpeg` downloads, embeds tags/artwork via `tags.rs`, swaps stream DB entry to local path. |
| **Lyrics / Stream / Updater Workers** | `lyrics.rs`, `streaming.rs`, `updater.rs` | On-demand background | `mpsc::Sender` results | Non-blocking `reqwest` (rustls) HTTP calls to LRCLIB, iTunes Search API, GitHub Releases API, and `yt-dlp` subprocesses. |
| **Global Hotkey / SMTC / Tray Pump** | `platform/windows.rs` | Background / UI subclass | `mpsc::Sender<PlatformEvent>` | Forwards Windows media keys, SMTC seek/play/pause/volume events, tray clicks, and `ITaskbarList3` button clicks into `BeatsApp`. |

### Concurrency Invariants (Never Violate)
1. **Never lock a `Mutex` inside the audio render callback.** All audio sample transfers use `SpscAudioRing` with `Ordering::Acquire` / `Ordering::Release` atomics, and playback position uses lock-free `base_pos_bits: AtomicU64`.
2. **Never run `trim_working_set()` while audio is actively playing.** Trimming the process working set while playing can page out active audio buffers and cause micro-stutters; trimming is strictly gated to idle/paused states.
3. **Never issue blocking SQLite writes on the UI thread while a scan is running.** `library/db.rs` maintains two separate SQLite connections in WAL mode (`write_conn` and a `PRAGMA query_only = ON` `read_conn` with `busy_timeout = 5000`), ensuring UI reads never stall behind background scans.

---

## 5. Audio Engine & Bit-Perfect Signal Chain

### 5.1 Lock-Free Wait-Free Ring Buffer (`SpscAudioRing`)
Located in `src/audio/engine.rs`, `SpscAudioRing` replaced the legacy `Mutex<SharedPlaybackBuf>` in `v1.4.4`:
- **Capacity:** `262,144` stereo frames (`524,288` `f32` samples = **2.0 MB fixed RAM**, ~5.94 seconds at 44.1 kHz or ~1.36 seconds at 192 kHz).
- **Indexing:** Power-of-two bitmask (`& (CAP - 1)`) with monotonically advancing `AtomicUsize` `write_pos` and `read_pos` cursors.
- **Seek / Track-Change Flush (`sync_flush()`):** When the audio stream is paused and the user seeks or switches tracks, the consumer callback is not draining the ring. `sync_flush()` safely resets the ring state from the decoder side when playback is paused so stale audio from the previous track never bleeds on resume.

### 5.2 Dual Output Backends & Bit-Perfect Exclusive Mode
- **WASAPI Shared Mode (`cpal` in `src/audio/engine.rs`):** Default output path. Runs full DSP chain (10-band RBJ EQ, preamp, bass boost, stereo width, balance, mono, channel swap, soft limiter, ReplayGain/LUFS leveling, gapless crossfade).
- **WASAPI Exclusive Mode (`src/audio/wasapi_exclusive.rs`):**
  - Opens the audio endpoint in event-driven `AUDCLNT_SHAREMODE_EXCLUSIVE` mode using native sample rates (44.1 kHz – 192 kHz+) and negotiates optimal PCM bit depth (32-bit float / 32-bit int / 24-bit packed / 16-bit int).
  - **True Bit-Perfect Bypass:** When Exclusive Mode is active, software EQ, DSP transformations, loudness leveling, and crossfade are **bypassed completely** so unmodified PCM reaches the DAC.
  - **Virtual Mixer Safety:** Detects known virtual software mixers (e.g., FxSound, FxStudio, Voicemeeter) or unsupported endpoint formats and gracefully falls back to WASAPI Shared Mode with a clear status notice rather than crashing or hanging.

### 5.3 Constant-Volume Guarantee & Multi-Channel Downmix
To prevent loudness jumps across heterogeneous libraries (MP3, FLAC, Opus, 5.1 surround FLAC, YouTube streams):
- **ITU-R BS.775 Stereo Downmix (`src/audio/decoder.rs`):** Multi-channel audio (3ch through 7.1ch) is downmixed using standardized coefficients (`Center: 0.7071`, `Surround: 0.7071`, `LFE` attenuated/excluded) with peak-safe normalization so surround tracks never clip or play louder/quieter than stereo tracks.
- **Neutral Defaults (`src/config.rs`):** `limiter: false` and `leveling: "off"` by default so no hidden dynamic compression alters volume unless explicitly enabled by the user.
- **Sleep-Timer Mid-Fade Restoration (`src/player.rs`):** If a user cancels or pauses during a sleep-timer fade-out, the saved pre-fade volume is restored cleanly so the app never gets stuck at reduced volume.
- **SMTC / OS Volume Sync (`src/platform/windows.rs` & `src/ui/app.rs`):** `PlatformEvent::SetVolume` synchronizes mute state (`muted = vol <= 0.0`) with the UI slider and engine gain.

### 5.4 DSP & Telemetry (`src/audio/dsp.rs` & `src/audio/analyzer.rs`)
- **10-Band Parametric EQ (`dsp.rs`):** Robert Bristow-Johnson (RBJ) Audio EQ Cookbook biquad peaking filters at `31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz` (±12 dB), plus low-shelf Bass Boost, Preamp, Stereo Width (M/S matrix), Balance, Mono sum, L/R Channel Swap, and optional Soft Limiter. Ships with **14 built-in presets** (*Flat, Bass Boost, Deep Bass, Treble, Vocal, Rock, Electronic, Hip-Hop, Jazz, Classical, Acoustic, Loudness, Late Night, Headphones*) plus custom user presets.
- **Signal Analyzer (`analyzer.rs`):** Implements ITU-R BS.1770 / EBU R128 K-weighting filters for **Momentary (400 ms)**, **Short-Term (3 s)**, and **Integrated LUFS**, real-time L/R RMS & Peak meters, Dynamic Range (**DR**), and a zero-allocation 3-bar reactive level snapshot (256 scalar ops directly on the sample window) used by the animated green bars in Songs and Queue.

### 5.5 Multi-Format Decoding (`src/audio/decoder.rs`)
- **Native Rust (`symphonia` with `all` features):** FLAC, ALAC (M4A), WAV, AIFF/AIF, MP3, AAC/M4A, OGG Vorbis, Opus/WebM/MKV.
- **Automatic FFmpeg Pipe Fallback:** Automatically invokes `ffmpeg.exe` (and `ffprobe.exe` for duration/stream info) from `PATH` or `%APPDATA%\Beats\bin\` for APE (Monkey's Audio), WavPack (`.wv`), DSF (DSD/SACD), WMA, and live YouTube Music HTTP streams.

---

## 6. Library, Dual-Connection SQLite WAL & Metadata Pipeline

Database file location: `%APPDATA%\Beats\library.db` (configured with `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000`).

### 6.1 Dual-Connection Architecture (`src/library/db.rs`)
- `write_conn: Mutex<Connection>` — Exclusively handles schema migrations, scanner upserts, play-count increments, playlist mutations, tag saves, and lyrics cache writes.
- `read_conn: Mutex<Connection>` — Opened with `PRAGMA query_only = ON`, serving UI queries (Songs, Albums, Artists, Search, Smart Lists) concurrently with background writes without blocking frames.

### 6.2 Core Database Schema
| Table | Key Columns & Purpose |
| :--- | :--- |
| **`tracks`** | `id`, `path` (UNIQUE), `title`, `artist`, `album_artist`, `album`, `genre`, `year`, `track_number`, `disc_number`, `duration`, `bitrate`, `sample_rate`, `bit_depth`, `channels`, `codec`, `is_lossless`, `is_hires`, `play_count`, `last_played`, `date_added`, `is_favorite`, `replaygain_track_db`, `replaygain_album_db`, `stream_url`, `source_type` (`local` / `stream`), `file_mtime`. |
| **`playlists`** | `id`, `name`, `created_at` — User-created and imported M3U/M3U8/YouTube/Spotify playlists. |
| **`playlist_tracks`** | `playlist_id`, `track_id`, `position` — Ordered join table with cascade deletes. |
| **`lyrics_cache`** | `track_key` (artist+title normalized), `synced_lrc`, `plain_lyrics`, `source`, `fetched_at` — Offline cache for LRCLIB lookups. |
| **`kv_meta`** | `key`, `value` — Schema versioning and lightweight metadata flags. |

### 6.3 The 8 Smart Lists
Computed dynamically via indexed SQL queries in `src/library/db.rs`:
1. **Recently Played** (`last_played IS NOT NULL ORDER BY last_played DESC LIMIT 100`)
2. **Most Played** (`play_count > 0 ORDER BY play_count DESC, last_played DESC LIMIT 100`)
3. **Recently Added** (`ORDER BY date_added DESC LIMIT 100`)
4. **Favorites** (`is_favorite = 1 ORDER BY artist, title`)
5. **Never Played** (`play_count = 0 ORDER BY date_added DESC`)
6. **Discovery Mix** (Randomly sampled unplayed/low-play tracks; in `v1.5.3`, clicking Discovery Mix automatically starts playing randomized tracks from the list)
7. **Lossless** (`is_lossless = 1` — FLAC, ALAC, WAV, AIFF, APE, WavPack, DSF)
8. **Hi-Res** (`is_hires = 1` — Lossless AND `bit_depth >= 24` OR `sample_rate > 48000`)

### 6.4 Metadata, Lyrics & Streaming Subsystems
- **Self-Healing Tag Engine (`src/library/tags.rs`):** Uses **magic-byte probing** rather than trusting file extensions (preventing failures on `.m4a` files that are actually MP3/WebM or misnamed FLACs). Includes automatic **FLAC ID3v2-prefix stripping/repair** when writing tags to FLAC files corrupted by legacy taggers.
- **Synced Lyrics Resolution Order (`src/library/lyrics.rs`):**
  1. Embedded tag lyrics (`USLT` / Vorbis `LYRICS` / MP4 `©lyr`)
  2. Co-located `.lrc` sidecar file next to the audio file
  3. Local SQLite `lyrics_cache`
  4. Online **LRCLIB** API (`https://lrclib.net/api/get` & `/api/search`) with background library-wide batch fetching.
- **Streaming & Offline Downloads (`src/library/streaming.rs`, `src/library/downloader.rs`):**
  - Wraps external `yt-dlp.exe` (+ `ffmpeg.exe`) for YouTube Music search, audio stream URL resolution, and YouTube/Spotify playlist import.
  - Offers one-click `yt-dlp.exe` installation into `%APPDATA%\Beats\bin\`.
  - Runs a **3-worker download queue** that downloads audio, embeds full tags + cover art via `tags.rs`, and atomically swaps the `tracks` database record from `stream` to `local`.

---

## 7. UI Architecture, Rendering & Design System

### 7.1 Visual Grammar & Tonal Hierarchy (`src/ui/style.rs`)
- **Pure Black Canvas:** `#000000` outer background with `#121212` floating rounded panels (`10 px` radius) and subtle `1 px` hairline borders (`#242424`).
- **Accent Palette:** Signature Beats Green (`#1ED760`) for active playback indicators, active sidebar state, and reactive bars; high-contrast `#FFFFFF` pills for primary actions.
- **Dynamic Ambient Cover-Art Glow:** `ui/art.rs` extracts the dominant saturated color from the active track's album art and interpolates it smoothly across the top of the main content panel.
- **Chrome Layout (`v1.5.3`):** Top-left app logo removed; Back (`<`) and Forward (`>`) navigation buttons sit flush at the absolute top-left corner, followed by centered Home button + Global Search pill (`Ctrl+K`), and top-right Queue toggle + custom Win32 Minimize / Maximize / Close buttons.
- **Global Search Exit (`v1.4.4+`):** Typing in Global Search immediately switches to live results without clicking the magnifying glass; clicking the `×` clear button clears the query and returns the user to their **last opened non-Search tab/page**.

### 7.2 Icon Architecture (Sprite Sheet vs. Procedural Vectors)
Beats intentionally splits icons into two systems for sharpness and minimal binary size:
- **Raster Sprite Sheet (`assets/sidebar_icons.png`, 8 KB):** Houses 18 monochrome navigation icons for the collapsible sidebar (loaded once as a single GPU texture via `egui::Context::load_texture` and sampled by UV rect).
- **Procedural Vector Icons (`src/ui/style.rs` & `src/ui/app.rs`):** Transport controls (Play/Pause, Previous, Next, Shuffle, Repeat), Sidebar Collapse/Expand, Back/Forward arrows, Search magnifying glass, Clear `×`, Heart/Favorite, Fullscreen, and Window Chrome buttons are drawn directly via `egui::Painter` primitives (`line_segment`, `circle_filled`, `convex_polygon`, cubic Bézier curves mapped from 24×24 SVG coordinates) for razor-sharp rendering at any Windows DPI scaling (100%–250%).
- **Custom Sliders & Chips (`src/ui/style.rs`):** `beats_slider` (horizontal seek/volume/settings sliders), `beats_vslider` (10-band vertical EQ faders), `chip_button` (unified pill buttons used for Now Playing `Analyzer`, `Lyrics`, and `Search online`), and `pill_button` (Settings tabs & sort filters).

### 7.3 Virtualization, Artwork LRU & Adaptive Repaint
- **Strict Row Virtualization:** Songs, Albums, Artists, and Queue use `ScrollArea::show_rows(...)`, rendering only visible rows on screen so scrolling 10,000+ tracks keeps CPU flat.
- **Bounded LIFO LRU Artwork Cache (`src/ui/art.rs`):**
  - Maximum **96** GPU textures at `128×128` (~6 MB VRAM/RAM total) with true LRU eviction on access, plus 1 full-resolution hero texture for Now Playing / Fullscreen.
  - LIFO worker queue guarantees rapid scrolling prioritizes the currently visible viewport and discards stale off-screen decode requests.
- **Adaptive Repaint Cadence (`src/ui/app.rs`):**
  - **Playing & Visible:** 30–60 fps (smooth seek bar, reactive green bars, LUFS meters, synced lyrics highlight).
  - **Paused & Visible:** Drops to **2.5 fps** (`400 ms` interval).
  - **Minimized / Hidden to Tray:** Drops to **2 fps** (`500 ms` interval) to keep CPU near 0% while still servicing background timers and platform events.

### 7.4 Reliable Session Persistence (`v1.5.3`)
To ensure Beats resumes the exact last-played track after Windows shutdown, reboot, or sleep:
1. **Immediate Save on Track Change:** Whenever a new track starts, `config.last_track_id` and `config.last_position` are flushed immediately to `%APPDATA%\Beats\config.json`.
2. **Frame-1 Overwrite Guard (`last_saved_track_id`):** Prevents the very first UI frame after launch (before the decoder reports position) from overwriting `last_position` with `0.0`.
3. **15-Second Periodic Checkpoint:** While playing, playback position is checkpointed every 15 seconds so sudden power loss or OS reboot never loses progress.
4. **SQLite Fallback:** If `config.json` lacks a valid `last_track_id`, startup falls back to the most recent row in SQLite `recent_played`.

---

## 8. Windows 11 Native OS Integration & Auto-Updater

### 8.1 Native Win32 Window Subclassing (`src/platform/windows.rs`)
- **DWM Dark Mode & Rounded Corners:** Calls `DwmSetWindowAttribute` with `DWMWA_USE_IMMERSIVE_DARK_MODE` and `DWMWCP_ROUND` so the borderless `eframe` window gets native Windows 11 rounded corners and drop shadow.
- **Native Aero Snap & Resize (`WM_NCCALCSIZE`, `WM_NCHITTEST`):** Subclasses the `HWND` to return `HTCAPTION` for the draggable top bar, `HTLEFT`/`HTRIGHT`/`HTTOP`/`HTBOTTOM` + corners for native 8-way resize borders, and `HTMAXBUTTON` support for Windows 11 Snap Layouts.
- **Zero-Jitter `F11` Fullscreen:** Saves exact `WINDOWPLACEMENT` + style flags before switching to monitor bounds and restores cleanly without multi-frame flicker.
- **Windows 11 EcoQoS Opt-Out (`disable_power_throttling`):** Explicitly disables `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` via `SetProcessInformation(ProcessPowerThrottling)` at startup so Windows 11 does not throttle Beats onto low-power efficiency cores when minimized (eliminating minimized audio glitches).
- **Taskbar Hover Controls (`ITaskbarList3`):** Registers Previous / Play-Pause / Next buttons directly on the Windows taskbar hover preview thumbnail and updates the Play/Pause icon state dynamically.
- **Windows SMTC (`souvlaki`) & Zero-Pileup Artwork Cleanup:**
  - Broadcasts Track Title, Artist, Album, Playback Status, Timeline Position, and Cover Art to the Windows 11 Quick Settings media card, lock screen, and third-party overlays.
  - Cover art is exported to `%TEMP%\beats_smtc_<track_id>.jpg` via `export_smtc_cover()`. Every track change and app exit invokes `cleanup_smtc_covers()`, deleting all older `beats_smtc_*.jpg` files so temporary files **never** pile up on disk.
- **System Tray & Global Media Keys:** `tray-icon` provides minimize-to-tray + context menu; `global-hotkey` binds system-wide media keys even when Beats is unfocused.

### 8.2 Dual-Mode Silent Atomic Auto-Updater (`src/platform/updater.rs`)
Queries `https://api.github.com/repos/GreenDiary/Beats/releases/latest` (respecting semantic version comparison against `CARGO_PKG_VERSION`):
- **Installed Mode** (detected when installed via Inno Setup): Downloads `Beats-X.Y.Z-setup-x64.exe` and launches it silently (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`), then exits cleanly.
- **Portable Mode** (standalone `Beats.exe`): Downloads `Beats-X.Y.Z-portable-x64.exe` alongside the running executable, performs an atomic rename-swap (`Beats.exe` → `Beats.exe.old`, new file → `Beats.exe`), restarts the new binary, and cleans up `.old` on next boot.

---

## 9. Complete Module-by-Module Function Reference

| File | LOC | Primary Structs / Enums | Key Functions & Responsibilities |
| :--- | :---: | :--- | :--- |
| `src/main.rs` | 52 | — | `main()` — Configures `env_logger`, calls `platform::windows::disable_power_throttling()`, configures borderless `eframe::NativeOptions`, launches `BeatsApp`. |
| `src/config.rs` | 236 | `Config`, `EqPreset`, `LevelingMode` | `Config::load()`, `Config::save()`, `Config::config_dir()`, `Config::bin_dir()`, `default_eq_presets()` (14 presets), neutral defaults (`limiter: false`, `leveling: "off"`). |
| `src/player.rs` | 516 | `Player`, `RepeatMode`, `PlayState`, `SleepTimer` | Queue management (`play_tracks`, `enqueue`, `remove_from_queue`, `reorder_queue`, `next`, `prev`, `toggle_shuffle`, `cycle_repeat`), `seek()`, `set_volume()`, `set_muted()`, sleep-timer fade & mid-fade volume restore, session save/restore. |
| `src/audio/engine.rs` | 1240 | `AudioEngine`, `SpscAudioRing`, `AudioCmd`, `AudioEvent`, `TrackInfo` | `SpscAudioRing` (`new`, `push_slice`, `pop_slice`, `sync_flush`, `available`), `AudioEngine::new()` (spawns `ABOVE_NORMAL` decoder thread + `HIGHEST` cpal Shared callback), gapless pre-loading, crossfade mixer, `base_pos_bits: AtomicU64`, output device enumeration. |
| `src/audio/wasapi_exclusive.rs` | 498 | `ExclusiveOutput` | Event-driven `IAudioClient` exclusive-mode stream setup, sample-rate/format negotiation, virtual mixer detection (FxSound/FxStudio), bit-perfect PCM write loop, graceful fallback to Shared Mode. |
| `src/audio/decoder.rs` | 636 | `AudioDecoder`, `DecodedStream`, `AudioMetadata` | `open_decoder()` (Symphonia native + FFmpeg pipe fallback), `ffprobe_metadata()`, `decode_next_packet()`, ITU-R BS.775 multi-channel-to-stereo downmix (`3ch`–`7.1ch`), `seek_to()`. |
| `src/audio/dsp.rs` | 453 | `DspChain`, `Biquad`, `DspParams` | `Biquad::peaking_eq()`, `Biquad::low_shelf()`, `DspChain::process_block()` (10-band EQ, preamp, bass boost, stereo width, balance, mono, swap, soft limiter), `frequency_response_db()` (feeds UI EQ curve). |
| `src/audio/analyzer.rs` | 339 | `SignalAnalyzer`, `AnalyzerSnapshot` | K-weighting biquad filters, ITU-R BS.1770 Momentary/Short-Term/Integrated LUFS, L/R RMS & Peak dBFS, Dynamic Range (`DR`), zero-allocation 3-bar reactive level computation. |
| `src/library/db.rs` | 864 | `LibraryDb`, `Track`, `Album`, `Artist`, `Playlist`, `SmartList` | `LibraryDb::open()` (dual WAL connections: `write_conn` + `query_only` `read_conn`), schema init/migrations, `upsert_track()`, `query_tracks()`, `search()`, `query_smart_list()` (8 Smart Lists), `record_play()`, `toggle_favorite()`, M3U import/export, `lyrics_cache` CRUD. |
| `src/library/scanner.rs` | 189 | `LibraryScanner`, `ScanProgress` | `start_scan()` (`walkdir` recursive scan with `file_mtime` skip optimization), `start_watcher()` (`notify` debounced live folder monitoring). |
| `src/library/tags.rs` | 491 | `TrackTags`, `TagUpdate` | `read_tags()` (magic-byte format detection via Lofty + cover extraction), `write_tags()`, `strip_flac_id3v2_prefix()` (self-healing FLAC repair), `extract_cover_bytes()`. |
| `src/library/lyrics.rs` | 455 | `LyricsData`, `LyricsLine`, `LyricsSource` | `load_lyrics()` (embedded → `.lrc` → SQLite cache → LRCLIB), `parse_lrc()`, `search_lrclib()`, `fetch_all_missing_lyrics()` (background library batch fetcher). |
| `src/library/streaming.rs` | 770 | `StreamSearchResult`, `YtDlpStatus` | `find_yt_dlp()`, `find_ffmpeg()`, `download_yt_dlp()`, `search_youtube_music()`, `resolve_stream_url()`, `import_youtube_playlist()`, `import_spotify_playlist()`. |
| `src/library/downloader.rs` | 299 | `DownloadManager`, `DownloadJob`, `DownloadStatus` | 3-worker concurrent download pool, `enqueue_download()`, `yt-dlp` + `ffmpeg` execution, automatic Lofty tagging + cover embedding, DB stream-to-local swap. |
| `src/platform/windows.rs` | 1237 | `PlatformHandle`, `PlatformEvent` | `disable_power_throttling()`, `trim_working_set()`, `subclass_window()` (DWM dark/rounded, `WM_NCCALCSIZE`, `WM_NCHITTEST`, Aero Snap), `set_fullscreen()`, `ITaskbarList3` hover buttons, SMTC (`souvlaki`), `export_smtc_cover()`, `cleanup_smtc_covers()`, system tray, global hotkeys. |
| `src/platform/updater.rs` | 419 | `UpdateInfo`, `UpdateState` | `check_for_updates()`, `download_and_apply_update()` (Inno Setup silent installer vs. portable atomic `.exe` swap + restart). |
| `src/ui/app.rs` | 3442 | `BeatsApp`, `Page`, `SettingsTab`, `SortMode` | Root `eframe::App::update()` loop, adaptive repaint cadence, top chrome & Global Search (`×` exit-to-last-page), collapsible sidebar, Home / Songs / Albums / Artists / Playlists / Smart Lists / Discovery Mix autoplay / Now Playing / Fullscreen `F11` / Streaming / Settings / About pages, Queue drawer, keyboard shortcuts, session persistence. |
| `src/ui/style.rs` | 923 | Color & spacing constants | `apply_theme()`, `beats_slider()`, `beats_vslider()`, `chip_button()`, `pill_button()`, procedural 24×24 SVG-derived vector icons (Shuffle, Sidebar Collapse/Expand, Play/Pause, Prev/Next, Repeat, Back/Forward, Chrome buttons). |
| `src/ui/visuals.rs` | 324 | — | `draw_signal_analyzer()` (L/R bars, LUFS/Peak/DR, Hi-Res badge), `draw_eq_curve()` (real-time frequency response plot), `draw_reactive_bars()` (3-bar animated green playing indicator). |
| `src/ui/art.rs` | 328 | `ArtCache`, `DecodedArt` | Single-worker LIFO thumbnail decoder, 96-slot true-LRU `128×128` texture cache, hero cover texture loader, dominant ambient color extractor. |
| `src/ui/tageditor.rs` | 554 | `TagEditorState` | Batch Tag Editor modal (multi-track diffing, drag-and-drop/clipboard cover art, 1000×1000 iTunes Search API cover fetcher, async save). |
| `src/ui/lyrics_search.rs` | 195 | `LyricsSearchModal` | Interactive LRCLIB search modal with live line preview, synced/plain badges, and one-click save to cache + `.lrc`. |

---

## 10. Developer Onboarding & Step-by-Step Workflows

### 10.1 Prerequisites & Local Build (Windows 11 x64)
1. Install **Visual Studio Build Tools** with the *Desktop development with C++* workload (MSVC linker + Windows SDK).
2. Install **Rust (stable)** via [rustup.rs](https://rustup.rs/) targeting `x86_64-pc-windows-msvc`.
3. Clone and verify:
   ```powershell
   git clone https://github.com/GreenDiary/Beats.git
   cd Beats
   cargo check --target x86_64-pc-windows-msvc
   cargo test --target x86_64-pc-windows-msvc
   cargo build --release --target x86_64-pc-windows-msvc
   ```
   Output binary: `target\x86_64-pc-windows-msvc\release\Beats.exe`.

### 10.2 How to Add a New Feature Safely
- **Adding a New UI Page:**
  1. Add a variant to `enum Page` in `src/ui/app.rs`.
  2. Add a sidebar entry (either referencing an icon slot in `assets/sidebar_icons.png` or adding a vector helper in `src/ui/style.rs`).
  3. Wire navigation history (`navigate_to()`) so Back `<` / Forward `>` and Global Search `×` exit automatically track it.
  4. Render inside `BeatsApp::render_main_content()` using `ScrollArea::show_rows` for any list > 50 items.
- **Adding a New Persistent Setting:**
  1. Add the field to `Config` in `src/config.rs` with `#[serde(default = "...")]` so existing `config.json` files deserialize cleanly without resetting user preferences.
  2. Expose the control in the appropriate `SettingsTab` in `src/ui/app.rs` and call `self.config.save()` on change.
- **Adding a New DSP Stage:**
  1. Implement the per-sample/per-block math in `src/audio/dsp.rs` with zero heap allocations inside `process_block()`.
  2. Update `DspParams` (passed lock-free / swapped cleanly into the render path).
  3. Ensure the stage is **skipped** when WASAPI Exclusive Mode is active to preserve bit-perfect output.
- **Adding a New Keyboard Shortcut:**
  1. Handle the key combo in `BeatsApp::handle_shortcuts()` in `src/ui/app.rs` (guarding against `!ctx.wants_keyboard_input()` so typing in Search or Tag Editor never triggers playback shortcuts).
  2. Document it in the **Settings → Shortcuts** table in `src/ui/app.rs` and in `README.md`.

### 10.3 CI/CD & Release Pipeline (`.github/workflows/build.yml`)
- **Automated Build & Test:** Every push to `main` runs `cargo test --target x86_64-pc-windows-msvc` and `cargo build --release --target x86_64-pc-windows-msvc` on `windows-latest`.
- **Docs-Only / Website-Only Pushes (No Compile):** Include `[skip ci]` in the commit message when updating only `README.md`, `ARCHITECTURE.md`, or `docs/` so GitHub Actions skips compilation while GitHub Pages still publishes `docs/`.
- **Cutting a New Release (`vX.Y.Z`):**
  1. Bump `version` in `Cargo.toml`, `installer/Beats.iss`, `README.md`, `docs/index.html`, and `docs/app.js` (`FALLBACK_VERSION`).
  2. Commit to `main`, create and push annotated tag `git tag vX.Y.Z && git push origin vX.Y.Z`.
  3. GitHub Actions automatically compiles `Beats.exe`, builds the Inno Setup installer (`Beats-X.Y.Z-setup-x64.exe`), packages `Beats-X.Y.Z-portable-x64.exe` and `Beats-X.Y.Z-portable-x64.zip`, and publishes the GitHub Release.
  4. The live website (`docs/app.js`) automatically hydrates the new version, download URLs, and exact MB file sizes from the GitHub Releases API.

---

## 11. Probable Problems, Pitfalls & Battle-Tested Solutions

Every item below was encountered and solved during Beats development. Future maintainers should check this list first when debugging regressions:

| # | Probable Problem / Symptom | Root Cause | Battle-Tested Solution in Beats |
| :-: | :--- | :--- | :--- |
| 1 | **Audio stutters or crackles when minimized** | Windows 11 EcoQoS throttles minimized processes onto low-power cores, and `trim_working_set()` can page out active audio buffers. | Call `disable_power_throttling()` at startup, elevate render/decoder thread priorities (`HIGHEST` / `ABOVE_NORMAL`), use lock-free `SpscAudioRing`, and **never** call `trim_working_set()` while playing. |
| 2 | **Sudden volume jumps between songs or surround FLACs** | Unnormalized 5.1/7.1 downmixing, active soft-limiter/leveling defaults, or sleep-timer fade not restoring pre-fade gain. | Use ITU-R BS.775 downmix coefficients in `decoder.rs`, keep `limiter = false` and `leveling = "off"` by default, restore pre-fade volume on sleep-timer cancel, and sync mute state in `PlatformEvent::SetVolume`. |
| 3 | **Last-played track resets to `0:00` or wrong song after reboot** | Frame 1 after startup wrote `0.0` back to `config.json` before the decoder loaded the restored position. | Guard startup saves with `last_saved_track_id`, save immediately on track switch, checkpoint every 15s while playing, and fall back to SQLite `recent_played`. |
| 4 | **Stale audio bursts on resume after seeking while paused** | `SpscAudioRing` consumer callback is paused and not draining old frames queued before the seek. | Call `SpscAudioRing::sync_flush()` when paused during seek/track switch. |
| 5 | **WASAPI Exclusive Mode fails or hangs on some PCs** | Virtual audio mixers (FxSound, FxStudio, Voicemeeter) or Bluetooth endpoints reject exclusive mode or non-standard sample rates. | Detect virtual mixers and unsupported formats in `wasapi_exclusive.rs` and automatically fall back to WASAPI Shared Mode. |
| 6 | **Rust `float_literal_f32_fallback` compiler warnings/errors** | Newer Rust toolchains flag `Stroke::new(1.5, color)` when the literal's type is ambiguous between `f32` and `f64`. | Always annotate stroke widths explicitly with `_f32` (e.g., `Stroke::new(1.5_f32, col)`). |
| 7 | **Field typo regressions in large `app.rs` (e.g. `track_cache` vs `tracks_cache`)** | `BeatsApp` has dozens of state fields; editing without running `cargo check` can slip typos into CI. | Always run `cargo check --target x86_64-pc-windows-msvc` locally (or audit all `self.<field>` references) before pushing. |
| 8 | **FLAC tag writes fail or corrupt playback** | Some downloaded FLAC files have an illegal ID3v2 header prepended before the `fLaC` magic bytes. | `tags.rs` detects and strips prepended ID3v2 headers before writing Vorbis comments via Lofty. |
| 9 | **UI freezes during large library scans** | Single SQLite connection blocked UI reads behind scanner write transactions. | Keep `write_conn` and `query_only` `read_conn` strictly separated under WAL mode with `busy_timeout = 5000`. |
| 10 | **Temp folder fills up with SMTC cover JPEGs** | Windows SMTC requires a file URI for album art; writing a new temp file per track without cleanup leaks disk space. | `export_smtc_cover()` writes `%TEMP%\beats_smtc_<id>.jpg` and `cleanup_smtc_covers()` deletes previous files on every track change and clean shutdown. |
| 11 | **Global Search `×` button leaves user stranded on a blank list** | Clearing the search string kept `current_page == Page::Search`. | Track `last_non_search_page` and restore it immediately when the `×` button is clicked. |

---

## 12. Special Engineering Considerations & Future Roadmap

### Special Constraints Preserved by Design
- **Zero Telemetry & Offline-First:** Beats makes zero analytics or phone-home calls. Network access occurs *only* when the user explicitly triggers LRCLIB lyrics, iTunes cover art search, YouTube Music streaming/downloads, or GitHub update checks.
- **No Unnecessary Visual Bloat:** Real-time FFT spectrum analyzers were deliberately excluded to keep GPU/CPU overhead minimal and preserve the clean, audiophile Signal Analyzer focus (LUFS, Peak/RMS, DR).
- **Zero-Dependency Website (`docs/`):** The GitHub Pages site uses pure HTML/CSS/vanilla JS with zero build step or npm dependencies so any contributor can edit and push directly.

### Recommended Refactoring Roadmap for Future Teams (`v1.5+`)
1. **Modularize `src/ui/app.rs` (3,442 LOC):** Extract individual page renderers (`home.rs`, `songs.rs`, `now_playing.rs`, `settings.rs`, `queue.rs`, `streaming.rs`) into `src/ui/pages/` while keeping `BeatsApp` as a slim state coordinator.
2. **Unit & Integration Test Expansion:** Add headless unit tests for `SpscAudioRing` wraparound/flush invariants, `DspChain` biquad stability, ITU-R BS.775 downmix gain, and SQLite Smart List queries.
3. **Optional Hardware Media Key / ASIO Exploration:** Keep WASAPI Exclusive as the primary bit-perfect path; evaluate optional ASIO output only behind a Cargo feature flag so the default binary remains MIT-clean and dependency-light.

---

## 13. `v1.5.0` – `v1.5.3` Architectural & Feature Additions

### 13.1 Non-Blocking Streaming Pipeline & Buffering Ring (`engine.rs`, `streaming.rs`, `player.rs`, `style.rs`, `app.rs`)
- **Cancellable Process-Tree Stream Resolution**: Stream loads run off the UI thread with an `AtomicBool` cancel flag, 30 s per-attempt timeout budget, and Windows process-tree termination (`taskkill /PID <pid> /T /F`) so rapid track skipping never leaves orphan `yt-dlp.exe` or `ffmpeg.exe` processes.
- **Direct Seek-During-Load Handoff**: Seek requests issued while a stream is resolving are queued and passed directly into decoder initialization so playback starts immediately at the requested timestamp.
- **Animated `#1ED760` Buffering Ring**: A rotating green ring orbits the Play/Pause button while a stream resolves or buffers (`is_buffering()`).
- **Full Search-Result Queueing**: Clicking Play on a YouTube Music search result upserts and queues the full returned results list starting at the clicked index, enabling Next/Previous, Shuffle, and seamless auto-advance.

### 13.2 Stall-Protected Offline Downloader (`downloader.rs`, `scanner.rs`)
- **Temp-Dir Isolation & PID-Aware Sweep**: Downloads stage in `%TEMP%\beats_dl_stage\<pid>_<job>` with `--print-to-file after_move:filepath`, atomic `.beats_part` move, and non-destructive ` (2)` deduplication. Startup sweep checks live PIDs via `OpenProcess`/`GetExitCodeProcess` (`windows-sys 0.59`) so concurrent instances are never disrupted.
- **Inactivity Stall Timeout & Cancellation**: 90 s staging-folder growth timeout (30 min hard cap) with automatic fallback retry, `catch_unwind` + RAII worker-count guard, and a one-click `×` Cancel All button in the download toast.
- **Cover Art & Tag Accuracy**: Trims YouTube `hqdefault` letterbox bars, center-crops to 1:1 RGB8 JPEG, and distinguishes `"Downloaded (no cover art)"` from `"Downloaded (tags incomplete)"`.

### 13.3 Hardened Batch Tag Editor & 4 Entry Points (`tageditor.rs`, `tags.rs`, `db.rs`, `scanner.rs`, `app.rs`)
- **4 Entry Points**: Right-click track action card (replacing legacy `Ctrl`/`Shift` multi-select in `v1.5.12`), uniform collection header **Edit Tags** button, Album/Artist/Genre/Folder card right-click (and Folder chip), and `Ctrl+E`.
- **Atomic Writes & Safe Rename**: `write_tags` follows symlinks, copies to sibling `.beats_tag_tmp_<pid>_<seq>`, writes via Lofty, and atomically replaces via `fs::rename`. `update_track_path` runs inside a single SQLite transaction while the filesystem scanner is paused (retaining `fs_dirty` so changes flush cleanly on unpause).
- **Per-Field Dirty Tracking & Grouped Auto-Number**: `<mixed>` hints preserve untouched fields while cleared dirty fields erase tags; Auto-Number groups by `(parent_dir, albumartist, album, disc)` with natural filename sorting, DB-backed full album totals, optional "continue after highest track #", and live preview before confirm.
- **Non-Blocking Workers & Compact Viewport**: All batch operations run on background threads with `catch_unwind`, per-track cancellation, `> 200`-track confirmation, and in-place **Retry Failed** inside a `680 × 520` viewport matching Online Lyrics Search.

### 13.4 UI Polish & 1:1 Square Cover Art (`art.rs`, `style.rs`, `app.rs`)
- **1:1 Square Cover Art (`art.rs`)**: `crop_to_square` trims dark letterbox/pillarbox bars on non-square YouTube/Spotify thumbnails (16:9, 9:16, 4:3) and center-crops them to exact 1:1 squares for Homepage playlist cards, Queue, Now Playing, grids, and Windows SMTC while passing already-square album covers through untouched.
- **Responsive Collection Headers & Hover UX**: `show_track_table` dynamically wraps header action pills onto a clean second row when Sidebar + Queue narrow the center pane; `Delete` highlights with a solid `ACCENT_RED` pill and crisp white text on hover; Queue drawer rows highlight on hover and reveal a click-safe `×` remove button only while hovered.

### 13.5 `v1.5.3` Stability & Polish (`engine.rs`, `player.rs`, `style.rs`, `app.rs`, `lyrics_search.rs`, `tageditor.rs`)
- **Offline UX (`is_offline_error`, `paint_offline_icon`)**: Network/DNS failures across streaming, Spotify/YouTube import, playlist sync, LRCLIB lyrics search, and iTunes cover fetch now render a clean `"Uh oh, you are offline"` notification with a procedural vector broken-internet icon and bounded wrapping toast width.
- **Isolated Player Strip Transport**: Wrapped the 5 transport buttons in an explicit fixed-height (`44 px`) `Layout::left_to_right(Align::Center)` container so button-height changes (like the buffering ring) can never misalign `Shuffle`, `Prev`, `Play/Pause`, `Next`, and `Repeat`.
- **Stream Track-End Sync & Skip Prevention**: Scoped gapless/crossfade preloading strictly to local-to-local transitions, waited for `SpscAudioRing` to drain on stream EOF, guarded `EngineEvent::TrackEnded` against stale events in `player.rs`, and surfaced 0-frame stream failures as errors instead of silently skipping the next track — eliminating both skipped songs and the 2–3 s UI transition lag.
- **Streaming Collection Card Layout**: Stacked `Save as Playlist` and `Download All` cleanly below truncated long titles so imported YouTube/Spotify headers never collide.

### 13.6 `v1.5.3` Zero-Disk Streaming & Clean Download Cancellation (`streaming.rs`, `downloader.rs`)
- **Zero-Cache Streaming**: Passed `--no-cache-dir` to all `yt-dlp` streaming and download invocations so `yt-dlp` never writes extraction cache files to `%LOCALAPPDATA%\yt-dlp\cache\`.
- **Clean Cancellation Cleanup**: Added handle-release retry backoff in `TempDirGuard::drop`, cancel checks before artwork fetch / tagging / final move, and a cancellable 64 KB chunked cross-drive copy in `move_to_destination` so cancelling an offline download leaves zero partial files in `%TEMP%` or the Music folder.
- **Atomic Dependency Installers**: Verified one-click official download buttons for `yt-dlp`, `FFmpeg`, and `Deno` (JS runtime) on both the Streaming page and Settings → Streaming, and upgraded `download_ffmpeg_binary` to atomic `.tmp` → `rename`.

### 13.7 v1.5.4 — Resilient Streaming Disconnect Pause, Position-Preserving Resume & 0-Frame Fallback
- **FFmpeg Exit Status & Stderr Diagnostics (`src/audio/decoder.rs`)**: Added `AudioDecoder::failure_reason()`, `-rw_timeout 10000000` (10s socket timeout), and a bounded 4 KB background `stderr` drain thread in `FfmpegPipeDecoder` so the engine distinguishes clean EOF (`exit 0`) from network drops or HTTP 403/SABR rejections.
- **Pause-at-Position on Mid-Stream Disconnect (`src/audio/engine.rs`)**: When a stream terminates abnormally (non-zero FFmpeg exit or EOF >10s before known duration), `producer_loop` parks the track in `suspended_stream` at the exact playback position (`base_pos + played_frames / sr`), transitions to `PlaybackState::Paused`, and surfaces `"Uh oh, you are offline"` without falsely emitting `TrackEnded`. Pressing Play after reconnecting freshly resolves the URL and spawns `ffmpeg -ss <resume_pos>`.
- **Lazy Startup Stream Parking (`src/audio/engine.rs`)**: `EngineCmd::Load` with `autoplay: false` (e.g. `restore_session` on app restart) parks streaming tracks in `suspended_stream` without spawning `yt-dlp`/`ffmpeg` until the user presses Play, eliminating stale startup connections and expired URLs.
- **Automatic 0-Frame Fallback Retry (`src/library/streaming.rs`, `src/audio/engine.rs`)**: Added `resolve_stream_url_with_mode(..., force_fallback, cancel)`. If the primary `yt-dlp` URL yields 0 PCM frames (e.g. YouTube SABR/HTTP 403), the engine transparently retries once with anonymous mobile/VR clients (`android_vr,android,ios,mweb`, `-f bestaudio/best/18`) from the same timestamp before reporting an error.
- **Expanded FFmpeg Offline Detection (`src/ui/style.rs`)**: Added WinSock/FFmpeg network error patterns (`stream connection lost`, `i/o error`, `-10054`, `-10060`, `-138`, `timed out`, `could not resolve`) to `is_offline_error`.
- **Offline Resilience Audit Fixes (`src/ui/art.rs`, `src/audio/engine.rs`, `src/audio/decoder.rs`, `src/library/lyrics.rs`, `src/library/downloader.rs`, `src/ui/tageditor.rs`, `src/ui/app.rs`)**:
  - Shared 6 s timeout HTTP client in `ArtCache` + `export_smtc_cover`, 30 s remote thumbnail retry cooldown (never permanently blacklisting offline covers), and SMTC cover retry on resume.
  - Transparent single-click reconnect when resuming a stream paused ≥ 60 s or whose idle CDN socket closed during pause; seeking a paused stream parks cleanly in `suspended_stream` instead of spawning an idle FFmpeg pipe.
  - Short-circuited `lrclib_fetch_result` on network errors (eliminating 4× serial hangs) with automatic lyrics retry after reconnecting; routed Tag Editor artwork/lyrics and About updater errors through `is_offline_error` + `paint_offline_icon`.
  - Stopped batch "Download All" offline failure cascades with a single `"Uh oh, you are offline"` notice, and separated real local file I/O errors from clean `UnexpectedEof` in `SymphoniaDecoder` so disconnected USB/NAS drives pause instead of skipping the queue.
- **3-Tier 403-Proof Streaming Ladder (`src/audio/decoder.rs`, `src/audio/engine.rs`, `src/library/streaming.rs`, `src/player.rs`)**:
  - Dedicated FFmpeg `-user_agent` flag (stripping conflicting `Accept-Encoding`/`Host`/`Connection` headers), SABR/DRM format filtering in `extract_playable_url`, and updated `tv,android_vr,web_safari` fallback clients across both streaming and offline downloads.
  - Added `YtDlpPipeDecoder` (Tier 2): zero-disk RAM pipe (`yt-dlp --no-cache-dir --no-part -o -` → `ffmpeg -i pipe:0`) so `yt-dlp` handles YouTube SABR, PO tokens, TLS, and 403 retries natively whenever direct FFmpeg URLs return `403 Forbidden`, with immediate offline short-circuiting and full process-tree cleanup on stop/drop.

### 13.8 v1.5.5 — 403-Proof Streaming Finalization & Dead-Code Optimization Pass
- **Dead-Code Removal**: Removed superseded wrappers `resolve_stream_url` / `resolve_stream_url_cancellable` (`streaming.rs`), `load_lyrics` / `LyricsBatchRunner::is_running` (`lyrics.rs`), `filename_from_tags` (`tags.rs`), `Downloader::state` (`downloader.rs`), stale `#[allow(dead_code)]` on `Scanner::cancel`, and the unreachable streaming branch inside the local-only gapless/crossfade preloader (`engine.rs`).
- **Decoder & Engine Deduplication**: Extracted shared `read_pcm_f32le_frames`, `spawn_stderr_drain`, and `last_stderr_line` helpers in `decoder.rs`, and unified `open_resolved` in `engine.rs`.

### 13.9 v1.5.6 — Playlist Dedup & Row Removal, Auto-Advancing Queue, Native Regional Lyrics Shaping & UI Polish (`db.rs`, `player.rs`, `shaper.rs`, `visuals.rs`, `style.rs`, `app.rs`)
- **Playlist deduplication & hover `×` removal (`db.rs`, `app.rs`):** `add_to_playlist` now skips duplicates and returns `(added, skipped)` for clear toast feedback; `replace_playlist_items` and `replace_stream_with_local` also deduplicate. `remove_from_playlist` deletes a track and compacts positions, wired to a hover-only `×` button and context menu in `show_track_table` when viewing a playlist.
- **Auto-advancing queue (`player.rs`, `app.rs`):** Completed tracks automatically leave the queue on both `TrackEnded` and gapless/crossfade `TrackStarted` transitions (under Repeat Off; Repeat All rotates finished tracks to the tail; Repeat One keeps the track in place). `show_queue_drawer` scrolls forward once whenever the active track changes.
- **Native Windows complex-script lyrics shaping (`shaper.rs`, `visuals.rs`, `style.rs`):** Added `ShapedTextCache` using Win32 GDI/Uniscribe `DrawTextW` on a top-down 32-bit DIB with `Nirmala UI` + automatic Windows font linking, giving exact OpenType conjuncts, matra reordering, and mark placement for Hindi, Bengali, Punjabi, Tamil, Telugu, Kannada, Malayalam, Gujarati, Odia, Urdu/Arabic, and other regional scripts while keeping pure Latin lines on native `egui` text.
- **Downloading toast & titlebar polish (`app.rs`):** `beats_dl_toast` now matches `beats_toast` identically (`1.0 px` green border, bounded width, wrapping label), and the top-left active download indicator was enlarged from `14 px` to `20 px` with a `13 pt` bold count.
- **Silent batch lyrics embed (`app.rs`):** Combined `tag_editor.busy || batch_progress.is_some()` into `was_scanner_paused` (and paused immediately on clicking *Fetch All Lyrics for Library*) so the live file watcher never flashes `"Scanning library…"` during batch lyrics embedding.
- **Home `"All"` quick-play (`app.rs`):** Clicking `"All"` on Home now queues and plays `lib.all_tracks(&self.sort_order)`.

### 13.10 v1.5.7 — Uniform Play UX, Smooth Queue Slide, Accent Context Menus & Non-Overlapping Toasts (`player.rs`, `style.rs`, `app.rs`)
- **Uniform playback rules (`app.rs`):** Single-click, double-click, and cover art click now play immediately across every song list (Queue, Songs/Playlists/Smart/Search tables, Home Recently Played, and YouTube Music streaming rows), preserving `Ctrl`/`Shift` multi-select in track tables and debouncing rapid duplicate click+double-click triggers via `should_play_row` (`450 ms`).
- **Smooth queue slide-forward (`player.rs`, `app.rs`):** Added `queue_removed_gen` on `Player`; removing/rotating a finished track eases a `52 px` slide-out smoothly to `0 px`, and active-index jumps interpolate smoothly while yielding immediately to manual scrolling.
- **Accent-bordered right-click action menus (`style.rs`):** Elevated `visuals.window_fill` (`#181818`) and added a subtle green accent `window_stroke` (`rgba(30, 215, 96, 95)`) so context menus and submenus stand out crisply against `#121212`.
- **About & Sidebar polish (`app.rs`):** Removed the duplicate leading `"MIT License"` line inside the About license body, and made sidebar saved-playlist `×` buttons hover-only while reserving the `20 px` slot so labels never shift.
- **Unified non-overlapping notification stack (`app.rs`):** Merged `beats_dl_toast` and `beats_toast` into a single `Layout::bottom_up` `beats_notifications` area with identical frames, borders, wrapping, and an explicit `8 px` vertical gap.

### 13.11 v1.5.8 — Select-Only Single Click, Pure-Black Context Menu, Lightweight Queue Slide & Non-Colliding Notification Stack (`style.rs`, `app.rs`)
- **Single-click select-only rollback (`app.rs`):** Track tables restore single-click selection (`Ctrl`/`Shift` multi-select preserved) while double-click and cover-art / `▶` clicks trigger playback across track tables, Queue, Home Recently Played, and Streaming results.
- **Borderless pure-black context menus (`style.rs`):** `visuals.window_fill = BG_BLACK` (`#000000`, matching the bottom player strip) with `visuals.window_stroke = Stroke::NONE` removes the green border while giving clean contrast over `#121212` panels.
- **Lightweight 1-row queue slide (`app.rs`):** Removed `queue_scroll_anim` and `last_queue_active` so large queues never animate across hundreds of rows; retained only the clipped 1-row `queue_slide_px` ease when a completed track leaves the queue.
- **Non-colliding, button-independent notifications (`app.rs`):** Upgraded `toast: Option<_>` to a bounded `toasts: Vec<(String, Instant)>` queue rendered in a foreground `Area` (`Order::Foreground`, `Layout::top_down(Align::Max)` with explicit inner `Layout::left_to_right(Align::Center)` and bounded wrapped text containers) so `● DOWNLOADING` stays left, `×` stays right, wrapped notifications never overlap, and unrelated button presses never overwrite or disturb active toasts.

### 13.12 v1.5.9 — Persistent Queue Progression, Centered Smooth Queue Tracking & Playing-Only Green Row Border (`player.rs`, `app.rs`)
- **Persistent queue on natural song end (`player.rs`):** Removed destructive auto-removal (`advance_completed_track` / `queue_removed_gen`); natural `TrackEnded` and gapless `TrackStarted` now advance via `peek_next_index` while keeping every played track persistent in `self.queue`.
- **Smart centered smooth queue scrolling (`app.rs`):** Tracks real `ScrollAreaOutput::state.offset.y` (`queue_scroll_offset`) and smoothly glides the active playing track into the vertical center of the Queue drawer on every track change (natural end, gapless, next/prev, manual click, or reopening the drawer), pre-clamping far jumps to a 3-row glide so large queues never race across hundreds of rows, and yielding immediately to manual wheel or scrollbar scrolling.
- **Playing-only green row border (`app.rs`):** Moved the green row border in `show_track_table` from `is_sel` to `is_cur` (and matched Home Recently Played) so single-click selection uses subtle tonal highlight only, while the green border + green title + 3-bar visualizer belong exclusively to the currently playing track.

### 13.13 v1.5.10 — Tight Content-Fit Notification Pills, Download Scan-Flash Suppression & Select-on-Right-Click (`app.rs`)
- **Tight content-fit notification pills (`app.rs`):** Replaced expanding vertical `Label::wrap()` wrappers inside `beats_notifications` with exact `painter().layout(..., wrap_width)` + `allocate_exact_size(galley.size())` + `painter().galley(...)`, eliminating empty horizontal negative space while preserving clean multi-line wrapping and zero collision.
- **No scanning flash after downloads (`app.rs`):** Included `downloader.active_count() > 0` in scanner pause state and added a 6-second post-download `suppress_fs_scan_until` window that drains our own download's watcher dirty flag (since `DownloadEvent::Completed` already updates SQLite and refreshes UI caches directly).
- **Selected-row green border + right-click auto-select (`app.rs`):** Reverted green row borders to selected tracks (`is_sel`, keeping playing tracks with tonal fill + green title + 3-bar visualizer), and wired `secondary_clicked()` in both `show_track_table` and `show_queue_drawer` to select the target row (highlight + green border) on the same frame before opening the right-click context menu.

### 13.14 v1.5.11 — Pixel-Exact Notification Pills, Streaming-Only Buffering Ring, Vector Shell Icons & Single-Row Now Playing Header (`assets/action_icons.png`, `style.rs`, `visuals.rs`, `app.rs`)
- **Pixel-exact notification pills (`app.rs`):** Eliminated `ui.with_layout` full-width expansion inside `Frame::show` by allocating each toast pill directly to exact `galley.size()` + padding/icon geometry and painting rounded pills directly via `ui.painter().rect(...)` — zero wasted horizontal space on short toasts and zero collision on wrapped multi-line toasts.
- **Streaming-only buffering ring (`app.rs`):** Gated the green spinning buffering ring around Play/Pause strictly on `is_stream_cur` (`source != "local"`) and treated transient local `PlaybackState::Buffering` as seamless playing so offline tracks never flash the buffering ring or flicker the pause icon.
- **Pure-vector shell & player controls (`style.rs`, `app.rs`):** Implemented `queue_icon_button`, `sleep_timer_icon_button` (with upward `popup_above_or_below_widget`), and dynamic `volume_icon_button` (`Mute` / `Min` / `Max`) as resolution-independent `egui::Painter` vectors matching the user's exact SVG geometry.
- **Now Playing single-row icon controls (`assets/action_icons.png`, `style.rs`, `visuals.rs`, `app.rs`):** Embedded a 3-icon 64×64 pure-white RGBA sprite sheet (`Lyrics`, `SearchLyrics`, `Analyzer`) and moved `Search Lyrics Online` out of `show_lyrics_view` into a single-row Lyrics subgroup capsule (`[Lyrics] [Search Lyrics Online]`) alongside `[Analyzer]` in the Now Playing top bar.

### 13.15 v1.5.12 — Queue Drag-and-Drop Reordering, Player-Strip Queue Toggle, Animated Lyrics Capsule, Sidebar `+` Alignment & Right-Click-Only Selection (`player.rs`, `style.rs`, `app.rs`)
- **Queue icon repositioned to player strip (`style.rs`, `app.rs`):** Moved `queue_icon_button` out of the top-right titlebar into the player strip (`cols[2]`) between the Like (`♡`/`♥`) button and Sleep Timer (`zZ`), with transparent idle fill (`Color32::TRANSPARENT`) matching Sleep Timer and Volume.
- **Minimal Now Playing header with sliding Lyrics capsule (`app.rs`):** Removed the `NOW PLAYING` heading completely and swapped the Lyrics subgroup capsule so `[Lyrics]` sits on the left and `[Search Lyrics Online]` slides smoothly out to its right (`lyrics_search_slide` exponential interpolation) when Lyrics is active, collapsing into a 34×34 circle matching Analyzer when Lyrics is off.
- **Sidebar `+` button & geometrically aligned playlist creator (`style.rs`, `app.rs`):** Replaced the right-aligned `"+"` chip beside `PLAYLISTS` with pure-vector `new_playlist_plus_button` directly underneath `PLAYLISTS` aligned to the 20 px sidebar icon axis, opening a pixel-aligned 28 px `Name…` input and matching 28 px `Add` button row (`Enter` to submit, `Esc` to dismiss).
- **Right-click-only track selection (`app.rs`):** Removed `Ctrl`/`Shift` multi-select, `Ctrl+A`, and plain single-click selection (`selected_track: Option<i64>`). Hover highlights, double-click and cover-art click play, and right-clicking selects the target track (highlight + green border) while its action card is open, clearing automatically when the menu closes.
- **Drag-and-drop Queue reordering (`player.rs`, `app.rs`):** Added `Player::move_queue_item(from, to, s)` with exact `self.index` remapping, `orig_queue` mirroring when unshuffled, and immediate `sync_next_hint` updates. In `show_queue_drawer`, set `drag_to_scroll(false)` and matched `show_rows` stride (`48.0 + item_gap`) to row height, adding a 6 px deadzone (excluding cover art and hover `×`), 40 px edge auto-scroll, `#1ED760` drop-slot line with end-caps, floating `#000000` green-bordered title ghost, `Esc`/outside-drop cancel, and `last_queue_active` sync so reordering never triggers unwanted auto-scroll jumps.

### 13.16 v1.5.13 — Live-Shifting Queue Parking Slot, Zero-Overlap Playlist Input, Occlusion Render-Pause & Strict RAM/CPU Optimization (`windows.rs`, `art.rs`, `shaper.rs`, `app.rs`)
- **Non-overlapping sidebar playlist input (`app.rs`):** Replaced nested horizontal layout allocations for the `Name…` + `Add` row with mathematically split non-overlapping rects (`in_rect` + `8 px` gap + `add_rect`) and explicit text clipping (`clip_text(true)` + `set_clip_rect`), preventing input/button collision at any sidebar width.
- **Live-shifting blank parking space for Queue drag-and-drop (`app.rs`):** Removed the horizontal green drop line. While dragging a queue item, surrounding rows shift in O(1) inside `show_rows` (zero `Vec` allocations) to open a clean `48 px` rounded blank parking slot under the cursor; dropping commits `Player::move_queue_item`, while dragging outside or pressing `Esc` snaps every track back to its original slot.
- **Win32 full-occlusion render pause (`windows.rs`, `app.rs`):** Added `is_window_occluded()` using `GetForegroundWindow`, `IsIconic`, `DwmGetWindowAttribute` (`DWMWA_EXTENDED_FRAME_BOUNDS` + `DWMWA_CLOAKED`), and bounded Z-order traversal (`GetWindow(..., GW_HWNDPREV)`). When Beats is minimized or completely covered by another opaque window, UI rendering is skipped (500 ms background tick) while lock-free audio playback, gapless track transitions, SMTC, and downloads continue stutter-free.
- **Rock-solid right-click green selection border (`app.rs`):** Pinned row widget IDs via `ui.push_id(t.id, ...)` in `show_track_table` and `ui.push_id(i, ...)` in `show_queue_drawer` so dynamic hover `×` buttons never shift `egui`'s auto-IDs, and tracked open action cards directly inside the `context_menu` closure (`any_menu_open` / `any_q_menu_open`). The green selection border now stays visible for the entire time the action card is open and clears cleanly the instant it closes.
- **Strict RAM & CPU budget (`art.rs`, `shaper.rs`, `app.rs`):** Tightened `ArtCache` (`96 → 64` textures) and `ShapedTextCache` (`192 → 64` textures), added `ShapedTextCache::clear()` called on track switch and when minimized/occluded, and tuned visible repaint intervals (`33 ms` streaming-only buffering, `50 ms` Now Playing Analyzer, `100 ms` standard playback, `500 ms` paused/hidden) to keep peak RAM around 50–60 MB and active CPU around 1–3%.

### 13.17 v1.5.14 — Zero-Flash In-Window Lyrics Search Modal & Final Deep-Audit Release (`lyrics_search.rs`, `app.rs`)
- **Zero-flash in-window `Search Lyrics Online` modal (`lyrics_search.rs`, `app.rs`):** Replaced the secondary OS `winit` viewport (`ctx.show_viewport_immediate`) with a pure in-window AMOLED modal (`egui::Area` dimmed scrim + centered `#000000` rounded `egui::Window` with `BORDER_HAIRLINE`, custom header, and vector `close_button`). Opening or closing Search Lyrics Online in borderless fullscreen no longer creates/destroys a Win32 HWND, eliminating Windows DWM titlebar and taskbar flashing completely.
- **Occlusion-aware modal rendering & `Esc` priority (`app.rs`):** Moved `lyrics_search.show` below the `hidden` (minimized/occluded) early-return gate so hidden windows skip modal drawing as well, and prioritized closing the modal on `Esc` before exiting fullscreen.
- **Full repository deep-audit verified:** All 27 `.rs` files (~20,700 LOC) delimiter-balanced, zero `TODO`/`FIXME`/`HACK`/`XXX` markers, zero unguarded `unwrap()` panics on user paths, zero unused imports or dead non-trait functions, and all 9 versioned files (`Cargo.toml`, `src/config.rs`, `.github/workflows/build.yml`, `installer/Beats.iss`, `src/ui/style.rs`, `README.md`, `ARCHITECTURE.md`, `docs/index.html`, `docs/app.js`) synchronized to `1.5.14`.
### 13.18 v1.5.15 — Zero-Flash In-Window Tag Editor Modal & Zero Secondary Viewports (`tageditor.rs`, `app.rs`)
- **Zero-flash in-window AMOLED Tag Editor modal (`tageditor.rs`, `app.rs`):** Replaced the final remaining `ctx.show_viewport_immediate` secondary OS `winit` viewport in `src/ui/tageditor.rs` with a pure in-window AMOLED modal (`egui::Area` dimmed scrim + centered `#000000` rounded `egui::Window` with `BORDER_HAIRLINE`, inner `TopBottomPanel::bottom(...).show_inside` pinned footer + `CentralPanel::default().show_inside` scrollable body, track title in header, and vector `close_button`). Opening or closing Tag Editor in borderless fullscreen no longer creates or destroys any Win32 HWND, eliminating all DWM titlebar and taskbar flashing across the entire application.
- **Safe close & background worker isolation (`tageditor.rs`, `app.rs`):** Split `TagEditorState::poll_background(ctx)` (called above the `hidden` occlusion gate so active batch tag saves and artwork fetches finish cleanly and release `pause_scanner` even while minimized/occluded) from `TagEditorState::show(...)` (rendered below the `hidden` gate alongside `lyrics_search.show`). Centralized `TagEditorState::request_close()` preserves batch-cancel and unsaved-edit confirmation guards across backdrop clicks, header `×`, footer `Close`, and `Esc` (prioritized ahead of fullscreen exit). Throttled busy/art-fetch repaint polling from continuous `request_repaint()` to `66 ms` (`~15 FPS`) and removed dead `needs_focus` / `ViewportBuilder` / `ViewportId` code.
- **Modal shortcut isolation & crisp border preservation (`app.rs`, `tageditor.rs`):** Gated `handle_shortcuts` behind `modal_open = self.tag_editor.open || self.lyrics_search.open` so only `Esc` fires while a modal is open (preventing `Ctrl+S`/`Ctrl+K`/`F11`/`Space` from mutating background playback or navigation), and used `Color32::TRANSPARENT` + `show_separator_line(false)` on Tag Editor's inner panels so the outer `1.0 px` `BORDER_HAIRLINE` rounded stroke is never overdrawn.
- **Zero secondary OS viewports remaining:** Verified zero `show_viewport_immediate` calls anywhere in `src/`, clean delimiter balance across all 27 `.rs` files, and all 9 versioned files synchronized to `1.5.15`.
### 13.19 v1.5.16 — Zero-Flicker Win32 Maximize/Minimize/Restore & Titlebar Drag Isolation (`windows.rs`, `app.rs`)
- **Work-area-clamped maximized geometry & WGL blackout elimination (`windows.rs`):** Stripped `WS_POPUP` (set by `winit` for `with_decorations(false)`) in `apply_dark_rounded_frame()` when enabling native overlapped window styles (`WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU`), added a `WM_GETMINMAXINFO` handler (chaining to `ORIG_WNDPROC` first to preserve `min_inner_size`, then constraining `ptMaxPosition`/`ptMaxSize` to `mi.rcWork`), and clamped `WM_NCCALCSIZE` to `mi.rcWork` with a `1 px` bottom inset when an auto-hide taskbar makes `rcWork == rcMonitor`. Maximized Beats now respects the Windows 11 taskbar and never exposes a full-`rcMonitor` OpenGL client surface that triggers GPU exclusive-fullscreen display-mode blackouts on restore, maximize, or minimize.
- **Asynchronous `WM_SYSCOMMAND` & GDI background-erase suppression (`windows.rs`, `app.rs`):** Switched `minimize_window()` and `toggle_maximize_window()` from synchronous `ShowWindow(...)` (which re-entered `winit`'s `WndProc` mid-frame inside `eframe::App::update`) to asynchronous `PostMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE / SC_MAXIMIZE / SC_RESTORE, 0)`. Intercepted `WM_ERASEBKGND` in `taskbar_wndproc` returning `1`, added explicit `clear_color -> [0.0, 0.0, 0.0, 1.0]` on `BeatsApp`, bypassed the 250 ms occlusion throttle + triggered immediate `ctx.request_repaint()` when emerging from `was_minimized` (eliminating stale-black restore frames before focus arrives), preserved `WS_MINIMIZEBOX` during borderless fullscreen so `SC_MINIMIZE` always works, and guarded `restore_and_focus_window()` with `IsIconic` so tray clicks never un-maximize an already-maximized window.
- **Titlebar double-click vs. drag collision fix (`app.rs`):** Prioritized `bg_drag.double_clicked()` ahead of `bg_drag.dragged_by(PointerButton::Primary)` with a `>= 5 px` travel threshold before sending `ViewportCommand::StartDrag`, eliminating accidental OS drag-unmaximize collisions during double-clicks on the top bar.

### 13.20 Release v1.5.17 — Zero White Titlebar Flash, Spike-Free Sleep Timer, Custom Rounded Window Controls with Native Win11 Snap Layouts, Zero-Scramble Responsive UI & RAM/Battery Efficiency
- **Zero white titlebar strip on touchpad gestures / Task View / Alt+Tab (`src/platform/windows.rs`)**:
  - Intercepted `WM_NCPAINT` (`return 0`) and `WM_NCACTIVATE` (`return 1` while not iconic) in `taskbar_wndproc` so `DefWindowProcW` never paints a classic light Win32 non-client caption bar during focus or Task View transitions, and set `DWMWA_CAPTION_COLOR` (`35`) to pure `#000000` black in `apply_dark_rounded_frame()`.
- **Spike-free sleep timer fade-out (`src/player.rs`, `src/ui/app.rs`)**:
  - Upgraded the 15-second sleep countdown to a smooth perceptual squared curve (`orig * t * t`), forced `engine.set_volume(0.0)` before `engine.pause()`, and deferred restoring the user's original volume (`sleep_restore_at`) until `fade_pause_ms + 240 ms` after pausing (once the output ring is completely silent) — or immediately on early resume (`toggle`, `play_index`, `set_sleep`) and cancelled cleanly on manual volume changes (`set_user_volume`).
- **Custom Beats Rounded Window Controls + Native Windows 11 Snap Layouts (`src/ui/style.rs`, `src/ui/app.rs`, `src/platform/windows.rs`)**:
  - Kept Beats's signature `28×28` rounded (`6 px`) borderless window controls (`window_ctrl_button` + `close_button`, `SURFACE_HOVER` / `ACCENT_RED` hover, overlapping twin-square Restore Down glyph when maximized/fullscreen) while adding full native Windows 11 behavior.
  - Added lock-free `set_max_button_rect()` and `max_button_visual_state()` in `windows.rs` (with non-Windows stubs). `taskbar_wndproc` returns `HTMAXBUTTON` (`9`) on `WM_NCHITTEST` over the custom Maximize/Restore button so Windows 11 natively displays the 6-grid Snap Layouts flyout on hover, while intercepting `WM_NCMOUSEMOVE`, `WM_NCMOUSELEAVE` (`TrackMouseEvent`), `WM_NCLBUTTONDOWN`, `WM_NCLBUTTONUP`, `WM_NCLBUTTONDBLCLK`, `WM_MOUSEMOVE`, `WM_LBUTTONUP`, `WM_CAPTURECHANGED`, `WM_KILLFOCUS`, and `WM_ACTIVATE(WA_INACTIVE)` so `DefWindowProcW` never draws classic grey Win32 artifacts and clicks toggle maximize/restore asynchronously via `PostMessageW(WM_SYSCOMMAND, ...)`. Disabled `HTMAXBUTTON` automatically while `window_fullscreen`, `fullscreen_np`, `tag_editor.open`, or `lyrics_search.open` is active.
- **Zero-Scramble Responsive UI Across Every Windows 11 Window Size (`src/main.rs`, `src/ui/app.rs`)**:
  - Lowered `min_inner_size` from `920×620` to `620×500` for native Windows 11 Snap at any DPI scale; replaced rigid 3-column player bar and fixed-width titlebar rects with mathematically non-overlapping clipped zones; auto-collapsed sidebar to `66 px` icon rail below `960 px`; scaled Queue width adaptively (`232–316 px`) with stacked `QUEUE (N)` header below `268 px`; stacked `Songs` filter box above `horizontal_wrapped` sort chips below `650 px`; added adaptive track-row columns (`set_clip_rect`, hide index `< 330 px`, hide badge `< 380 px`, `fav_reserve`); stacked Now Playing Cover/Analyzer above Lyrics below `560 px`; wrapped Settings tabs (`horizontal_wrapped`) + clamped `ComboBox` width + stacked EQ `Reset Flat` below `340 px`; clamped Stream search/row floors and truncated Folders paths; clamped modal bounds.
- **Security, Panic-Safety & RAM/Battery Efficiency (`src/audio/decoder.rs`, `src/audio/engine.rs`, `src/ui/art.rs`, `src/ui/shaper.rs`, `src/library/streaming.rs`, `src/platform/windows.rs`, `src/ui/app.rs`)**:
  - Eliminated the last three non-regex production `.unwrap()` calls (`decoder.rs`, `engine.rs`, `art.rs`); hardened Deno/FFmpeg archive installers with PID-scoped temp dirs and extraction path-containment checks; verified `"--"` barriers on all `yt-dlp` calls and SQL whitelist in `db.rs`.
  - Tuned `ArtCache` to `50` thumbnails (`MAX_PENDING_JOBS = 14`, `MAX_MISSING_ENTRIES = 512`) and `ShapedTextCache` to `24` entries; allowed Windows 11 timer coalescing for laptop battery efficiency while keeping execution-speed throttling disabled for audio; trimmed cold working-set pages when hidden and relaxed idle/background repaint ticks (`200 ms` playing without analyzer, `1000 ms` hidden playing, `1500 ms` visible idle, `2000 ms` hidden idle) with zero compromise on bit-perfect audio playback.
  - Switched `.github/workflows/build.yml` to tag-only CI (`tags: ["v*"]` + `workflow_dispatch:`).

### 13.21 Release v1.5.18 — ScrollArea Clip-Rect Monotonicity Hotfix (`src/ui/app.rs`)
- **Track list & sidebar ScrollArea overflow fix (`src/ui/app.rs`)**: Replaced raw `ui.set_clip_rect(inner_rect)` (introduced in `v1.5.17` inside `show_track_list`'s `ScrollArea::show_rows`) and `ui.set_clip_rect(inner_in)` (latent since `v1.5.13` inside `show_sidebar`'s `ScrollArea`) — plus all 6 other `set_clip_rect` / `with_clip_rect` calls in `src/ui/app.rs` — with `ui.set_clip_rect(ui.clip_rect().intersect(...))` so no child `Ui` or painter can ever expand past its parent `ScrollArea` viewport clip rect when scrolling.
- **Clipped ScrollArea hover & exact `show_rows` geometry (`src/ui/app.rs`)**: Intersected all 4 `ScrollArea` row hover checks (`pl_row_rect`, queue `row_rect`, track list `row_rect`, stream `row_rect`) with `ui.clip_rect()` so rows scrolled behind headers/filter inputs never false-highlight on hover; matched `show_track_list`'s `show_rows` height to `50.0` (matching `allocate_exact_size(..., 50.0)`) and added `.id_salt(("track_list_scroll", title))` so switching playlists or smart lists never inherits stale scroll offsets.
### 13.22 Release v1.5.19 — Zero-Jitter Async Fullscreen & Smooth High-Hz Browsing (`src/platform/windows.rs`, `src/ui/art.rs`, `src/ui/app.rs`)
- **Zero-jitter borderless fullscreen enter/exit (`src/platform/windows.rs`)**: Converted `set_borderless_fullscreen(enable)` from a synchronous mid-frame `SetWindowLongW`/`SetWindowPos` mutation into an asynchronous `PostMessageW(hwnd, WM_APP_SET_FULLSCREEN, ...)` dispatch handled inside `taskbar_wndproc` after `eframe::App::update()` finishes swapping its current-size OpenGL frame. Added `SWP_NOCOPYBITS` (`0x0100`) to both enter and exit `SetWindowPos` calls so Win32 never blits old-size client bits across the resized window, removed legacy GDI `WM_SETREDRAW(0/1)` freezes on the OpenGL/DWM surface, added idempotent state gating, and triggered an immediate `EGUI_CTX.request_repaint()` once the resize completes. Saved exact screen coordinates via `GetWindowRect` on unmaximized entry (avoiding workspace-offset shift with top/left taskbars or multi-monitor setups), updated exit min-size clamp to `620×500`, guarded titlebar drag while `window_fullscreen` is active (`src/ui/app.rs`), and corrected the stale timer-coalescing doc comment on `disable_power_throttling()`.
- **Flat frame-pacing during high-Hz scrolling (`src/ui/art.rs`, `src/ui/app.rs`)**: Capped OpenGL thumbnail uploads in `ArtCache::poll()` to `MAX_UPLOADS_PER_FRAME = 3` (with automatic `ctx.request_repaint()` continuation when more decoded artwork is queued) to prevent multi-texture upload hitches on 120–240 Hz displays. Switched `BeatsApp::playlists_cache` to `Arc<Vec<Playlist>>` so sidebar, queue drawer, and track table scroll frames perform a zero-allocation `Arc::clone` instead of deep-cloning `Vec<Playlist>` every frame.
### 13.23 Release v1.5.20 — Atomic Fullscreen Layout Sync, Instant Lyrics Snap & Zero-Thrash Shaper (`src/platform/windows.rs`, `src/ui/app.rs`, `src/ui/visuals.rs`, `src/ui/shaper.rs`)
- **Atomic layout-synced fullscreen (`src/platform/windows.rs`, `src/ui/app.rs`)**: Added `is_borderless_fullscreen()` (`cfg(windows)` reading `IS_BORDERLESS_FULLSCREEN`, plus `cfg(not(windows))` atomic parity) and routed all 5 fullscreen toggle/exit sites (`F11`, `Esc`, titlebar double-click, titlebar Restore button, and player-bar fullscreen button) through `BeatsApp::request_fullscreen(ctx, window, np)`. `pending_fs: Option<(bool, bool)>` commits at the top of `BeatsApp::update()` before `handle_shortcuts` and before any panel draws only once `is_borderless_fullscreen() == window`, eliminating both pre-resize layout flips and mixed titlebar/sidebar frames on button exit.
- **Instant lyrics re-center across fullscreen toggles (`src/ui/app.rs`, `src/ui/visuals.rs`)**: Added `lyrics_no_anim_frames: u8` (set to `2` when `pending_fs` commits and decremented after drawing) and passed `animated = lyrics_no_anim_frames == 0` into `show_lyrics_view` (`ScrollArea::animated(animated)`) so `scroll_to_me` snaps cleanly instead of gliding across resize frames.
- **Zero-thrash complex-script lyrics cache (`src/ui/shaper.rs`)**: Replaced per-draw LRU eviction (`tick` / `last_used`) with `ui.ctx().cumulative_pass_nr()` frame-retention (`retain(|_, e| e.last_frame.saturating_add(1) >= frame)`), preventing 100% per-frame GDI/OpenGL re-rasterization thrashing on long Indic/RTL tracks (> 24 unique lines) while still dropping stale widths/tracks on subsequent misses and clearing on track change or window hide.

### 13.24 `v1.6.0` — Ranked Multi-Provider Lyrics, Full Regional Script Preview & Minimal Fullscreen Style Mutation
- **Ranked multi-provider cascading lyrics (`src/library/lyrics.rs`)**: Replaced single-provider LRCLIB fetching with a zero-new-crate cascading engine ranked best-to-least-good (**1. LRCLIB → 2. Unison → 3. NetEase Cloud Music**) sharing a single `OnceLock` keep-alive `reqwest::blocking::Client`. Auto-fetch short-circuits immediately on the first synced match (and immediately on offline/DNS error). Added a zero-dependency TTML-to-LRC converter for Unison rich-sync lyrics and persistent LRC attribution metadata headers (`[re:Unison]`, `[unison_url:...]`, `[unison_by:...]`, `[unison_curator:...]`).
- **Every regional script in Search Lyrics preview (`src/ui/lyrics_search.rs`, `src/ui/shaper.rs`, `src/ui/style.rs`, `src/ui/visuals.rs`)**: Routed complex-script preview lines through viewport-guarded `ShapedTextCache::draw_line` (covering Urdu/Arabic, Devanagari/Hindi, Bengali, Gurmukhi, Tamil, Telugu, Kannada, Malayalam, Gujarati, Odia, Thai, Khmer, Myanmar, and CJK at 0 MB startup font RAM), added lightweight Windows Arabic/Urdu fallback font (`tahoma.ttf`/`segoeui.ttf`) shared with `FontFamily::Monospace` at zero extra RAM, freed preview GPU textures via `shaper.clear()` on modal close, and added mandatory clickable Unison attribution footers in both preview and lyrics views.
- **Minimal fullscreen style mutation (`src/platform/windows.rs`)**: Stopped stripping/restoring `WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX` during borderless fullscreen transitions (relying on `WM_NCCALCSIZE`), toggling only `WS_MAXIMIZE` and `SWP_FRAMECHANGED` when entering from or exiting to a maximized window.

### 13.25 `v1.6.1` — Blazing-Fast True Cascading Lyrics Search & Responsive Modal UX
- **Millisecond true-cascading search (`src/library/lyrics.rs`)**: Replaced all-3-providers-in-series search (5–10s latency) with `search_online_lyrics_cascading` (0 = LRCLIB -> 1 = Unison -> 2 = NetEase Cloud Music) using a 4s per-request timeout. Stops immediately on the first provider that returns matches (milliseconds on LRCLIB hit), hydrates Unison `/lyrics/search` hits via `/lyrics/:id` when `lyrics` is omitted, and sends proper browser `User-Agent` + `Referer` + `Cookie: appver=2.0.2` headers to NetEase (capped to top 3 songs).
- **Responsive search button & live cascade controls (`src/ui/lyrics_search.rs`)**: Search button now disables and switches to `Searching…` with an animated `ui.spinner()` while in-flight, streams live provider stage updates (`Searching LRCLIB…` -> `Not in LRCLIB · Trying Unison…` -> `Not in Unison · Trying NetEase…`), and provides a one-click `Try Unison` / `Try NetEase` button to query the next provider on demand.
- **UI label sync (`src/ui/app.rs`, `src/ui/tageditor.rs`)**: Updated Settings -> Lyrics (`Auto-fetch lyrics online (LRCLIB · Unison · NetEase)`) and Tag Editor fetch messages.

### 13.26 `v2.0.0` — Modular UI Shell Refactor, Lean 2-Provider Lyrics Cascade, Dead-Code Cleanup & Zero-Style-Mutation Fullscreen
- **Modular `src/ui/app/` architecture (9 focused submodules)**: Split the 4,912-line `src/ui/app.rs` monolith into `src/ui/app/{mod,background,chrome,queue,library_views,now_playing,stream,settings,update}.rs` (each 222–850 LOC) with zero behavioral regressions, `pub(super) fn` cross-module `impl BeatsApp` methods, and `pub(super) use` parent re-exports.
- **Lean 2-provider lyrics cascade (`src/library/lyrics.rs`, `src/ui/lyrics_search.rs`, `src/ui/tageditor.rs`, `src/ui/app/settings.rs`)**: Removed NetEase Cloud Music completely (zero dead code, zero unused HTTP endpoints) so both auto-fetch and interactive Search Lyrics run a fast, reliable **1. LRCLIB → 2. Unison** stop-on-hit cascade with one-click `Try Unison` fallback and full regional-script preview rendering.
- **Dead visualizer cleanup (`src/config.rs`, `src/ui/visuals.rs`)**: Removed unused serialized fields (`visualizer_style`, `visualizer_bands`, `np_visualizer`) from `Settings` (backward-compatible with existing `settings.json` via `#[serde(default)]`) and cleaned stale doc comments in `src/ui/visuals.rs` while preserving all 4 active visualizers (`show_analyzer_card`, `paint_vinyl_hero`, `show_lyrics_view`, `paint_eq_curve`).
- **Zero-style-mutation borderless fullscreen (`src/platform/windows.rs`)**: Eliminated all `SetWindowLongW` calls during fullscreen enter/exit (relying on `WM_NCCALCSIZE` + `SWP_NOCOPYBITS | SWP_NOSENDCHANGING | SWP_NOZORDER | SWP_NOACTIVATE`) and guarded `is_window_maximized()` during borderless fullscreen so DWM never re-runs non-client frame animation or blits stale frames on Windows 11.

### 13.27 `v2.0.1` — Windows 11 Fullscreen Taskbar Fix, Constant-Width Search Modal & Zero-Warning Build
- **Restored Windows 11 fullscreen & F11 taskbar hiding (`src/platform/windows.rs`)**: Restored stripping `WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MAXIMIZE` on fullscreen enter (and restoring `orig_style` on exit) and removed `SWP_NOSENDCHANGING`, satisfying Windows 11 Explorer's fullscreen Shell detection so both F11 and Fullscreen Now Playing reliably hide the taskbar while keeping async `PostMessageW`, `SWP_NOCOPYBITS`, `DWMWA_TRANSITIONS_FORCEDISABLED`, and `is_window_maximized()` guards.
- **Constant-width Search Lyrics modal & automatic-only fallback (`src/ui/lyrics_search.rs`, `src/library/lyrics.rs`)**: Removed the manual `Try Unison` button and `start_stage`/`last_stage` plumbing so Unison runs strictly as an automatic fallback when LRCLIB returns 0 matches. Locked the Search/Searching button to a constant `112×30 px` pill with a constant `TextEdit` width (accounting for frame margins) and moved `ui.spinner()` to the status row so the modal never expands horizontally while searching.
- **Zero compiler warnings (`src/library/lyrics.rs`)**: Removed unread `album_name` and `duration` fields from `LyricsHit` and unread `album_name` from `LrclibHit` for a clean 0-warning, 0-error release build.

### 13.28 `v2.0.2` — EQ Dedup, Titlebar Search Clip Fix, Folders Action Fix, Live-Playback Tag Saving & Per-Song Folder Art
- **Equalizer duplicate `Flat` chip removed (`src/ui/app/settings.rs`)**: Skipped `"Flat"` in the `EQ_PRESETS` chip loop so `Reset Flat` is the single flat reset button (highlighted when active).
- **Global search box right-side clipping fixed (`src/ui/app/chrome.rs`)**: Added `.desired_width(edit_w).clip_text(true)` on the titlebar `TextEdit`, bounded `ui.set_max_width(inner_w)`, reserved `20 + item_spacing.x + 2` for the clear `×` button, and added `4 px` pill stroke breathing room so long queries scroll smoothly inside the pill without clipping.
- **Folders page `Edit Tags` & `Remove` buttons fixed (`src/ui/app/update.rs`)**: Removed `.interact(Sense::click())` from the outer `card_frame()` (which created a click-stealing overlay over the child buttons) and scoped the right-click context menu strictly to the left folder-info block.
- **Live-playback tag, artwork & embedded-lyrics editing across all codecs (`src/audio/engine.rs`, `src/library/tags.rs`, `src/ui/tageditor.rs`, `src/ui/lyrics_search.rs`, `src/ui/app/mod.rs`, `src/ui/app/update.rs`)**: Added synchronous `EngineCmd::ReleaseHandles` and `EngineCmd::ReleasePreloadedNext` barriers so Windows closes active/preloaded audio decoder `File` handles before atomic tag/artwork replacement (fixing `Access is denied (os error 5)` on OPUS and all other codecs), seamlessly reloading and resuming playback at the exact prior timestamp with refreshed cover art and SMTC metadata. Added a 5-attempt × 50 ms `fs::rename` retry in `write_tags` for transient Windows Defender/indexer locks.
- **Per-song folder cover art matching (`src/library/tags.rs`)**: Rewrote `find_folder_art` to match (1) exact audio filename stem, (2) normalized track-number-stripped stem, and (3) configured album-folder names (`cover`, `folder`, `front`, `album`, `artwork`), removing the arbitrary first-`.jpg` fallback that caused mixed-folder songs without embedded art to share a single unrelated image. Added unit tests in `folder_art_tests`.

### 13.29 `v2.0.3` — Playlist Rename, Favorite Sync & Toasts, Clean Sidebar Geometry & True Bit-Perfect Exclusive Mode
- **Saved playlist title editing (`src/library/db.rs`, `src/ui/style.rs`, `src/ui/app/mod.rs`, `src/ui/app/library_views.rs`)**: Added `Library::rename_playlist`, crisp vector `paint_edit_title_icon` (Lucide `square-pen`), inline edit icon button next to playlist titles, and right-click `"Edit playlist title…"` context menu opening an inline `TextEdit` with `Save` / `Cancel` (`Enter` / `Esc`).
- **Queue drawer favorite sync & consistent favorite toasts (`src/ui/app/background.rs`, `src/ui/app/chrome.rs`, `src/ui/app/library_views.rs`)**: Toggling favorite via `Ctrl+D`, the player strip heart button, or any context menu now consistently invalidates `queue_cache_ids`, refreshes current page data, and shows the matching `"Added to Favorites"` / `"Removed from Favorites"` toast.
- **Sidebar playlist cleanup & rounded right edge fix (`src/ui/app/chrome.rs`)**: Removed the buggy hover `×` delete buttons from sidebar saved playlist rows (deletion lives cleanly in each playlist page's `Delete` button). Added `.default_width(panel_w)` and bounded inner `content_w` / `content_h` so un-collapsing the sidebar always preserves its rounded right corners matching the Queue drawer.
- **True bit-perfect WASAPI Exclusive mode (`src/audio/engine.rs`, `src/ui/app/settings.rs`)**: Passed `exclusive_active` into `BeatsAudioSource` to bypass play/pause fade-in and fade-out ramps completely when Exclusive Mode is active, and clearly disabled/annotated EQ and software DSP controls in Settings (`Audio` and `Equalizer` tabs) while bit-perfect Exclusive output is engaged.

### 13.30 Release `v2.0.4` — Compact Circular Rename Controls, Vertical Alignment & Collision-Free Header
- **Compact Vector Save / Cancel Icons (`src/ui/style.rs`, `src/ui/app/mod.rs`, `src/ui/app/library_views.rs`)**: Replaced wide text `Save` / `Cancel` chips in the saved-playlist title rename editor with crisp `18 px` vector `paint_check_circle_icon` (`check-circle`) and `paint_x_circle_icon` (`x-circle`) buttons inside `22 px` click targets, pixel-locked to `TextEdit`'s exact vertical center (`r.rect.center().y`) with green/red hover feedback.
- **Collision-Free Inline & Narrow-Pane Header Budgeting (`src/ui/app/library_views.rs`)**: Evaluated `editing_this_pl` before `fits_inline`, requiring at least `186 px` of left budget (`130 px` input + `56 px` for the two circular icon buttons) to remain inline and dynamically clamping `TextEdit` width to `(left_budget - 56.0).clamp(130.0, 220.0)` when inline (stacking action buttons underneath automatically on narrow/split panes). Measured playlist `title_w` at `23.0 px` and sized the narrow-mode truncated title container to `(stacked_title_w + 4.0).min(max_lbl_w)` so the edit icon stays adjacent to short titles and never clips on long titles.
- **Single Clear Rename Entry Point & Navigation Cleanup (`src/ui/app/library_views.rs`, `src/ui/app/mod.rs`)**: Removed the redundant right-click context menu and `Sense::click()` from the playlist title so renaming is triggered solely via the always-visible pencil icon button, and cleared `rename_playlist_id` / `rename_playlist_buf` / `rename_playlist_focus` inside `BeatsApp::navigate()`.

### 13.31 Release `v2.0.5` — Glitchless Live Tag-Edit Audio Handle Hot-Swap & Subtle Rename Accents
- **Zero-Flicker Live Playback Handle Hot-Swap (`src/audio/engine.rs`, `src/player.rs`, `src/ui/app/mod.rs`, `src/ui/app/update.rs`)**: Replaced the stop-flush-reload cycle during live Tag Editor saves and Search Lyrics embedding with an in-place handle hot-swap (`EngineCmd::ReleaseHandles` + `EngineCmd::ReopenCurrent`). `ReleaseHandles` now drops only the OS file handle (`active_dec` / preloaded next) while leaving the live SPSC ring buffer (~2.0 s already-decoded PCM headroom), playback state, and WASAPI output completely untouched; `ReopenCurrent` reopens the updated path and seeks to the exact ring tail timestamp (`released_resume_pos`) without flushing a single frame.
- **Subtle Playlist Rename Icon Accents (`src/ui/app/library_views.rs`)**: Toned down the `check-circle` (Save) and `x-circle` (Cancel) hover states from bright `#1ED760` / `#EB5757` glows to understated muted sage (`rgb(138, 196, 158)`) and muted rose (`rgb(200, 138, 138)`) strokes on a soft neutral `rgba(255, 255, 255, 14)` hover fill, with `TEXT_SECONDARY` idle.

### 13.32 Release `v2.0.6` — Audio Hardening, Android UI Accent Parity & Liquid Glass Sidebar Pills
- **Audio & DSP Safety Hardening (`src/audio/decoder.rs`, `src/audio/dsp.rs`, `src/audio/engine.rs`, `src/audio/wasapi_exclusive.rs`)**: Added ITU-R BS.775 normalized multi-channel stereo downmix weights, `sanitize_sample` and finite-output guards across decoder, Biquad DSP, `BeatsAudioSource`, and WASAPI Exclusive `F32`, `ResetRequired` recovery cap, and dynamic HE-AAC/SBR sample-rate resampler sync.
- **Playing Track Row Green Accent & Title Parity (`src/ui/style.rs`, `src/ui/app/mod.rs`, `src/ui/app/library_views.rs`, `src/ui/app/queue.rs`)**: Replaced neutral grey `SURFACE_ACTIVE` playing-row fills with Android-matched subtle green accent `SURFACE_PLAYING_ROW` (`rgba(30, 215, 96, 28)` / `0x1C1ED760`) and `SURFACE_PLAYING_ROW_HOVER`, paired with `ACCENT_GREEN_TITLE` (`#2CD868`) across track lists, Home Recently Played, and the Queue drawer.
- **Liquid Glass Sidebar & Home Pills (`src/ui/style.rs`)**: Added `paint_liquid_glass_pill` (frosted 3-stop vertical gradient fill + seamless 1px specular vertical-gradient rim border matching Android `BeatsBottomNav`) to `nothing_nav_button` (expanded and compact icon rail) and `home_circle_button`.
- **Now Playing & About Layout Polish (`src/ui/app/now_playing.rs`, `src/ui/app/settings.rs`, `src/ui/visuals.rs`, `src/ui/app/library_views.rs`)**: Aligned artwork + metadata vertically with lyrics when the analyzer is hidden, refined About button layout, tightened lyrics spacing, and removed the redundant `"To get you started"` Home subtitle.

### 13.33 Release `v2.0.7` — Windowed-Sinc Polyphase Resampler, Resilient Probing & Surround Loudness Parity
- **48-Tap Blackman-Harris Windowed-Sinc Resampler (`src/audio/dsp.rs`)**: Replaced 2-point linear interpolation with a 48-tap / 128-phase Blackman-Harris polyphase filter (`-110.3 dB` ultrasonic alias rejection at 30 kHz, zero per-chunk heap allocations) with 6 golden DSP & resampler unit tests.
- **Transparent Soft-Limiter Knee (`src/audio/dsp.rs`)**: Raised optional limiter knee from `0.89` (`-1.0 dBFS`) to `0.96` (`-0.35 dBFS`, ceiling `0.995`) while keeping default flat/EQ-off playback 100% bit-transparent.
- **Resilient Probing & Large Artwork Support (`src/audio/decoder.rs`)**: Lifted Symphonia's default 1 MiB metadata / 4 MiB visual caps (`Limit::None`), enabled gapless probing, added hint-free retry and `SeekOffsetFile` container-magic resync past prepended ID3v2/junk bytes, and upgraded multi-channel downmixing to un-attenuated ITU-R BS.775 stereo loudness with `soft_limit_downmix`.
- **Expanded Scanner Formats (`src/config.rs`)**: Added `mp2`, `m4b`, `3gp`, `3ga`, `amr`, `awb`, and `ac3` to `AUDIO_EXTS`.

### 13.34 Release `v2.0.8` — Native Opus/Ogg Hardening, Crisp 512px Now Playing Art, Obsidian Liquid Glass & Smart Queue Scoring
- **Native Opus & Oversized-Art Ogg Decoding (`Cargo.toml`, `src/audio/decoder.rs`)**: Added pure-Rust `opus-pure = "0.2"` directly into `SymphoniaDecoder` (1–8ch Opus in Ogg, WebM, Matroska, and MP4 with ITU-R BS.775 downmix and zero negative R128 attenuation) plus `StreamingOggOpusDecoder` (RFC 3533/7845 streaming Ogg Opus reader that skips arbitrarily large `OpusTags` cover art with 0 RAM overhead). Standard local formats now decode natively without spawning `ffmpeg.exe`.
- **Single-Slot HD Now Playing Cover Art (`src/ui/art.rs`, `src/ui/app/now_playing.rs`)**: Added `ArtCache::get_hd` (`HD_DIM = 512`, `FilterType::CatmullRom`, no-upscale guard) decoded on the existing `beats-art-worker` thread. Displays crisp artwork on Now Playing with instant 128px fallback and at most ~1 MB extra VRAM for the active track only.
- **Refined Obsidian Liquid Glass Pill (`src/ui/style.rs`)**: Tuned `paint_liquid_glass_pill` with smoother capsule geometry (`SLICES = 24`, `ARC_STEPS = 16`), restrained translucent obsidian fill (`alpha 28 -> 11 -> 18`), crisp inner top-edge optical highlight, and a tighter 1px specular rim (`alpha 78 -> 18 -> 38`).
- **Multi-Signal Song Suggestions & Queue Anti-Clumping (`src/library/db.rs`, `src/player.rs`)**: Upgraded `similar_tracks` with zero-overhead SQL scoring across exact/collaborator artist tokens, album continuity, genre, release era proximity, favorites, play affinity, and freshness jitter; upgraded `add_similar` with queue deduplication and back-to-back artist anti-clumping.

### 13.35 Release `v2.0.9` — Streaming Ogg Vorbis, HE-AAC Auto-Routing, Backup & Diagnostics, and Android-Matched Obsidian Glass Pill
- **Streaming Ogg Vorbis Decoder (`src/audio/decoder.rs`)**: Added `StreamingOggVorbisDecoder` (RFC 3533 Ogg page reader feeding `symphonia` Vorbis) so Ogg Vorbis tracks with arbitrarily large embedded `VorbisComment` / `METADATA_BLOCK_PICTURE` artwork decode cleanly without hitting Symphonia's packet-size ceilings or spiking RAM, backed by a dedicated unit test.
- **Automatic HE-AAC / xHE-AAC Routing (`src/audio/decoder.rs`)**: Added MP4/M4A HE-AAC/SBR detection gated strictly on `find_binary("ffmpeg").is_some()` so systems with `ffmpeg` automatically route HE-AAC/SBR streams through FFmpeg at full sample rate while preserving zero-dependency native AAC-LC decoding when `ffmpeg` is absent.
- **Backup & Diagnostics Suite (`src/ui/app/settings.rs`, `src/config.rs`)**: Removed the inline `MIT LICENSE` card and embedded `LICENSE_TEXT` bloat from Settings; added a dedicated `BACKUP & DIAGNOSTICS` card with **Export Backup**, **Import Backup** (schema validation, `volume`/`crossfade` range clamping, active playback session preservation, and case-insensitive playlist merging), and secret-free **Export Diagnostics**.
- **Android-Matched Obsidian Liquid Glass Sidebar Pill (`src/ui/style.rs`)**: Ported Android `BeatsBottomNav`'s exact dark obsidian pill onto Windows sidebar navigation and Home controls—3-stop dark obsidian gradient (`#363638` → `#18181A` → `#242426`), crisp 1px specular vertical rim (`0x66` / `0x1C` / `0x3D`), `0.75px` anti-aliased feather, `34.0px` expanded pill height, horizontally centered sidebar labels, and removal of the muddy hover `circle_filled` in `home_circle_button`.

### 13.36 Release `v2.0.12` — Text-Only Expanded Sidebar Pills & Screen-Centered Notification Toasts
- **Expanded Sidebar Icon Removal (`src/ui/style.rs`)**: Updated `nothing_nav_button` to render sidebar PNG sprite icons only in collapsed/compact rail mode while keeping expanded navigation buttons cleanly text-only and dead-center inside the Obsidian Liquid Glass pill (with hover tooltips only when long playlist labels truncate).
- **Screen-Centered Notification Stack (`src/ui/app/update.rs`)**: Re-anchored `beats_notifications` from `Align2::RIGHT_BOTTOM` to `Align2::CENTER_BOTTOM` (`vec2(0.0, -108.0)`) with `.movable(false)` and `Layout::top_down(Align::Center)` so all toasts and download pills stack cleanly centered above the bottom player bar.
