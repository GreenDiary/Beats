# Beats — System Architecture & Technical Reference

> **Version**: `1.4.4` · **Target**: `x86_64-pc-windows-msvc` (Windows 11) · **Language**: Rust (Edition 2021)  
> For the user-facing overview, screenshots, and download links, see [README.md](README.md).

---

## 1. Architectural Philosophy & Design Goals

Beats is engineered as a **single-binary, native Windows 11 desktop music player** designed around four core invariants:

1. **Zero-Stutter Audio Priority**: Audio decoding, DSP filtering, and CPAL/WASAPI output run on isolated threads and never wait on UI rendering, database queries, or artwork decoding. The UI thread reads live audio telemetry using non-blocking `try_lock()`.
2. **Bounded Memory & Ultra-Low Idle CPU**: Every subsystem that touches large libraries (thousands of tracks and high-res cover art) is strictly bounded—UI lists are row-virtualized (`show_rows`), artwork decoding runs on a single LIFO background worker with a fixed 96-slot true-LRU `128×128` texture cache, and idle Windows memory is periodically trimmed via `SetProcessWorkingSetSize`.
3. **Borderless Native Chrome without Losing OS Ergonomics**: Rather than fighting Windows 11 with a frameless `WS_POPUP` window that breaks Aero Snap and taskbar animations, Beats keeps native `WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU` styles while intercepting `WM_NCCALCSIZE` and `WM_NCHITTEST` in a subclassed Win32 `WndProc`.
4. **Resilient Real-World Media Handling**: Audio files in real libraries frequently have misnamed extensions (e.g., MP3/M4A saved as `.flac`), invalid prepended ID3v2 headers on FLAC streams, or non-standard timestamp tags. Beats sniffs magic bytes, falls back to FFmpeg pipes for exotic codecs/streams, and self-repairs malformed headers atomically on tag write.

---

## 2. High-Level System & Thread Topology

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│                         MAIN UI THREAD (eframe / egui)                       │
│  BeatsApp::update() — OpenGL (glow) rendering, layout, input, state machine  │
│  Repaint cadence: 40ms (Analyzer/Scan) | 66ms (Playing) | 400ms | 500ms min  │
└──────┬──────────────┬────────────────┬───────────────────┬───────────────────┘
       │              │                │                   │
       │ mpsc cmds    │ try_lock()     │ LIFO channel      │ mpsc / AtomicBool
       ▼              ▼                ▼                   ▼
┌──────────────┐ ┌────────────┐ ┌─────────────────┐ ┌──────────────────────────┐
│ Audio Engine │ │ Shared     │ │ beats-art-worker│ │ Background IO Workers    │
│ Thread       │ │ Analyzer   │ │ (1 thread)      │ │ • Scanner + notify watch │
│              │ │ (AudioRing │ │                 │ │ • Downloader (3 workers) │
│ • Symphonia  │ │  + LUFS/DR │ │ • Embedded/dir  │ │ • LyricsBatchRunner      │
│ • FFmpeg pipe│ │  + 3-band  │ │   art decode    │ │ • yt-dlp stream resolver │
│ • 10-band EQ │ │    mini EQ)│ │ • 128×128 resize│ │ • SQLite WAL (library.db)│
│ • Rodio/CPAL │ └────────────┘ │ • Ambient RGB   │ └──────────────────────────┘
└──────────────┘                └─────────────────┘
       ▲
       │ Win32 WndProc / COM / OS Callbacks
┌──────────────────────────────────────────────────────────────────────────────┐
│                    WINDOWS 11 PLATFORM LAYER (platform/windows.rs)           │
│  DWM dark/rounded frame · WM_NCCALCSIZE/WM_NCHITTEST · ITaskbarList3 COM     │
│  Windows SMTC (souvlaki) · Global Media Keys · System Tray · Working-Set Trim│
└──────────────────────────────────────────────────────────────────────────────┘
```

### Thread Inventory

| Thread / Pool | Responsibility | Concurrency Primitive |
| :--- | :--- | :--- |
| **Main UI Thread** | `eframe` event loop, `egui` immediate-mode layout, OpenGL texture uploads, Win32 WndProc dispatch | Single-threaded UI; polls `mpsc::Receiver` channels each frame |
| **Audio Engine Thread** | Decoding, gapless pre-buffering, crossfade mixing, 10-band biquad DSP, ReplayGain, soft limiter, Rodio/CPAL sink feeding | Command/Event `mpsc` channels + shared `AudioRing` (`Arc<Mutex<...>>`) |
| **Artwork Worker (`beats-art-worker`)** | Decodes embedded/folder artwork, resizes to `128×128` RGBA, computes dominant ambient RGB color | Single dedicated thread; bounded LIFO queue (newest visible viewport wins, stale scroll requests dropped) |
| **Library Scanner & Watcher** | Recursive `walkdir` indexing, `lofty` metadata extraction, `notify` filesystem watcher | Background thread + `AtomicBool` running/cancel flags + `mpsc` `ScanEvent`s |
| **Download Pool** | Parallel `yt-dlp` + `ffmpeg` transcoding, auto-tagging, stream-to-local DB swap | Up to 3 concurrent worker threads pulling from `Arc<Mutex<VecDeque<...>>>` |
| **Lyrics Batch Runner** | Library-wide LRCLIB synced lyrics fetching with polite rate limiting | Background thread + `AtomicBool` cancel flag + `mpsc` `BatchLyricsEvent`s |
| **OS Event Callbacks** | Global media keys (`global-hotkey`), Tray menu/clicks (`tray-icon`), Windows SMTC (`souvlaki`) | Pushes `PlatformEvent` into `SHARED_EVENTS` mutex + triggers `ctx.request_repaint()` |

---

## 3. Module-by-Module Codebase Map

The codebase comprises **25 Rust source files** organized into four domain packages plus top-level entry/coordinator modules:

```text
src/
├── main.rs                  # Process bootstrap, AppUserModelID, single-instance icon, eframe launch
├── config.rs                # App constants (APP_VERSION, APP_ID), persistent Settings (JSON), paths
├── player.rs                # High-level Player controller: queue, shuffle, repeat, session resume, DB play logging
├── audio/
│   ├── mod.rs               # Audio subsystem exports
│   ├── decoder.rs           # AudioDecoder trait, SymphoniaDecoder (native), FfmpegPipeDecoder (fallback/streams)
│   ├── dsp.rs               # 10-band RBJ biquad EQ, preamp, bass boost, stereo width, balance, mono, soft limiter
│   ├── analyzer.rs          # AudioRing, EBU R128 / ITU-R BS.1770 LoudnessMeter (LUFS/DR), zero-alloc 3-band mini_eq_bars()
│   └── engine.rs            # Playback engine thread, gapless transition, crossfade, AudioBackend trait (Rodio/CPAL)
├── library/
│   ├── mod.rs               # Library subsystem exports
│   ├── db.rs                # SQLite WAL persistence: tracks, playlists, smart lists, stats, search, schema migrations
│   ├── tags.rs              # Lofty magic-byte metadata reader/writer, FLAC ID3v2 prefix repair, iTunes artwork API
│   ├── scanner.rs           # Multi-folder WalkDir scanner, mtime incremental diffing, notify watcher, missing-file pruner
│   ├── lyrics.rs            # .lrc timestamp parser, embedded/sidecar loader, LRCLIB search/fetch, LyricsBatchRunner
│   ├── streaming.rs         # yt-dlp/ffmpeg binary discovery, YouTube Music search, YouTube/Spotify playlist import
│   └── downloader.rs        # 3-worker download queue, format conversion, metadata/cover embedding, track promotion
├── platform/
│   ├── mod.rs               # Cross-platform re-export facade
│   ├── updater.rs           # Silent, panic-isolated GitHub Releases background auto-updater (atomic swap)
│   └── windows.rs           # Win32 native integration (DWM, WndProc, ITaskbarList3, SMTC seeking, hotkeys, tray)
└── ui/
    ├── mod.rs               # UI subsystem exports
    ├── style.rs             # Borderless tonal design tokens, custom vector controls, reactive 3-bar visualizer, icons
    ├── app.rs               # BeatsApp shell, navigation history, all pages/views, keyboard shortcuts, overlays
    ├── art.rs               # ArtCache: single-worker LIFO decoder, 96-slot true-LRU 128×128 cache, ambient color extractor
    ├── visuals.rs           # Signal Analyzer card (L/R meters, LUFS/DR readout), live EQ curve, synced lyrics renderer
    ├── tageditor.rs         # Standalone batch Tag Editor modal (artwork drop/paste/iTunes, auto-number, filename tools)
    └── lyrics_search.rs     # Interactive online LRCLIB search & preview dialog
```

---

## 4. Deep Dive: Core Subsystems

### 4.1 Audio & DSP Pipeline (`src/audio/`)

1. **Decoding (`decoder.rs`)**
   - Primary decoder: **`SymphoniaDecoder`** handles FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, and Opus/WebM/MKV natively in Rust with sample-accurate seeking.
   - Fallback & Streaming decoder: **`FfmpegPipeDecoder`** spawns `ffmpeg` with `CREATE_NO_WINDOW` to decode exotic local formats (WMA, APE, WavPack, DSF) and live HTTP/YouTube Music streams into stereo `f32` PCM.
2. **Real-Time DSP Chain (`dsp.rs`)**
   - Every decoded stereo frame `[f32; 2]` passes through an in-place signal chain:
     1. **ReplayGain / Smart Loudness** target normalization (when enabled).
     2. **Preamp Gain** (`dB` → linear multiplier).
     3. **10-Band Parametric Equalizer** (`31 Hz` to `16 kHz`) implemented with Robert Bristow-Johnson (RBJ) peaking biquad filters (`Biquad`) plus **14 built-in presets** and user-saved custom presets.
     4. **Bass Boost** low-shelf filter.
     5. **Stereo Field Processing**: stereo width (Mid/Side scaling), L/R balance, mono downmix, and L/R channel swap.
     6. **Soft Limiter**: smooth `tanh`-style ceiling curve preventing hard digital clipping at `0 dBFS`.
3. **Real-Time Telemetry & Metering (`analyzer.rs`)**
   - Post-DSP stereo frames are pushed into a fixed-capacity ring buffer (`AudioRing`) and a K-weighted **`LoudnessMeter`** implementing **EBU R128 / ITU-R BS.1770** (400ms Momentary LUFS, 3s Short-Term LUFS, Integrated LUFS, True/Sample Peak, and Dynamic Range `DR`).
   - **Zero-Allocation 3-Band Mini Visualizer**: `AudioRing::mini_eq_bars(&self) -> [f32; 3]` scans the latest 256 stereo frames directly in the ring buffer using two 1-pole IIR filters (`lp_low`, `lp_mid`) and a first-order highpass difference (`s - prev`), converting Low/Mid/High RMS energy into normalized `[0.18..1.0]` bar heights with zero heap allocations and no FFT crate overhead.
4. **Output Backend (`engine.rs`)**
   - Output is abstracted behind the `AudioBackend` trait, implemented by both `RodioWasapiSharedBackend` (Shared Mode over `rodio`/`cpal`) and `WasapiExclusiveBackend` (native bit-perfect WASAPI Exclusive Mode with `IAudioEndpointVolume` system-volume sync, virtual-mixer detection, and automatic Shared Mode fallback).

---

### 4.2 Library, SQLite WAL & Self-Healing Tagging (`src/library/`)

- **SQLite WAL Persistence (`db.rs`)**
  - Stored at `%APPDATA%\Beats\library.db` in **Write-Ahead Logging (`WAL`)** mode so concurrent background scans and UI queries never block each other.
  - Tables cover `tracks`, `playlists`, `playlist_tracks`, `watched_folders`, and `play_history`, powering 8 dynamic **Smart Lists** (*Recently Played, Most Played, Recently Added, Favorites, Never Played, Discovery, Lossless, Hi-Res*) plus instant multi-column search.
- **Magic-Byte Tagging & Atomic FLAC Repair (`tags.rs`)**
  - **Reading (`open_tagged_relaxed`)**: Uses `lofty::probe::Probe::open(path)?.guess_file_type()` with `ParsingMode::Relaxed` before falling back to extension-based probing, ensuring files whose extension does not match their container (e.g., an MP3 or M4A renamed `.flac`) still read and save reliably.
  - **Writing (`write_tags_inner`)**: Saves via `TaggedFile::save_to(&mut file, WriteOptions::default())` so the writer uses the detected container type rather than the filename extension. Includes two single-retry self-healing paths:
    1. **Malformed timestamp frames**: Strips corrupt `RecordingDate`/`ReleaseDate`/`OriginalReleaseDate` frames and re-applies the clean numeric year.
    2. **Prepended ID3v2 header on FLAC**: Detects `ID3...` followed by `fLaC`, closes the read handle (preventing Windows `ERROR_SHARING_VIOLATION`), atomically writes the repaired stream to a `.flac.beats_tmp` sibling file, renames it into place, and retries the tag write.

---

### 4.3 UI Shell, Virtualization & Artwork Pipeline (`src/ui/`)

- **Borderless Tonal Design System (`style.rs`)**
  - Pure `#000000` outer shell, titlebar, gutters, and bottom player floor; floating `#121212` rounded (`10px`) borderless panels (`Stroke::NONE`); `#1A1A1A` elevated cards; `#242424` pill controls; `#1ED760` vibrant green active/playing/favorite accents; `#FFFFFF` primary CTAs.
  - All 18 sidebar icons are sliced via UV coordinates from a single embedded sprite sheet (`assets/sidebar_icons.png`), minimizing GPU texture binds.
- **Dynamic Ambient Cross-Fade (`art.rs`, `app.rs`)**
  - Whenever `beats-art-worker` decodes a track's `128×128` thumbnail, `extract_ambient_color(&ColorImage)` samples every 4th pixel, weights chromatic/saturated pixels higher than near-gray pixels, and normalizes luminance into a dark readable header range (`24..92`).
  - `CentralPanel` smoothly `lerp`s `ambient_color` toward the active track's accent color and paints a vertical top-down cross-fade gradient over `#121212`.
- **Bounded Artwork Worker & Virtualized Scrolling (`art.rs`, `app.rs`)**
  - **Problem solved**: Spawning threads per visible row or using a small FIFO cache causes 100% CPU and 400–500 MB RAM thrashing when scrolling large libraries.
  - **Architecture**: `ArtCache` uses **one** background thread (`beats-art-worker`) fed by a **bounded LIFO work stack** and a **96-slot true-LRU** texture cache capped at `128×128` pixels. When the user scrolls quickly, off-screen requests are superseded immediately and never decoded.
  - **Songs**, **Albums**, **Artists**, and **Queue** are all virtualized via `ScrollArea::show_rows(...)`, rendering only the rows visible in the viewport. `track_cache` uses zero-copy `std::mem::take` during frame rendering, and `sample_tracks` / `queue_tracks_cache` are cached rather than queried per frame.
- **Adaptive Repaint Cadence & Idle Memory Trimming (`app.rs`)**
  - `40ms` (25 fps): Playing on Now Playing with Signal Analyzer enabled, or during an active library scan.
  - `66ms` (~15 fps): Playing on other pages (drives the 3-bar audio-reactive visualizer and seek bar smoothly with minimal CPU).
  - `400ms` (2.5 fps): Paused/idle window.
  - `500ms` (2 fps): Minimized window — also trims `ArtCache` down to the currently playing track and calls `trim_working_set()`. Working-set trimming runs only once on minimize (eliminating periodic `pagefile.sys` writes), slider settings are debounced (`600 ms`), and all temp files are deleted immediately on completion or error.

---

### 4.4 Windows 11 Native Integration (`src/platform/windows.rs`)

- **App Identity & Icons**: Calls `SetCurrentProcessExplicitAppUserModelID("GreenDiary.Beats")` at startup and syncs the embedded `.ico` resource (`ICON_BIG` 48×48 + `ICON_SMALL` 16×16) via `WM_SETICON` so taskbar pinning, Alt+Tab, and SMTC share one consistent icon.
- **DWM Frame & Native Window Behavior**:
  - Applies `DWMWA_USE_IMMERSIVE_DARK_MODE`, `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, and `DWMWA_BORDER_COLOR`.
  - Subclasses `GWLP_WNDPROC` **before** enabling `WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU`:
    - `WM_NCCALCSIZE` returns `0` to suppress the OS titlebar while insetting `NCCALCSIZE_PARAMS.rgrc[0]` by `SM_CXSIZEFRAME + SM_CXPADDEDBORDER` when `IsZoomed(hwnd) != 0` so maximized windows never bleed off-screen.
    - `WM_NCHITTEST` provides 6px native resize borders (`HTLEFT`..`HTBOTTOMRIGHT`) when restored.
  - Titlebar buttons and double-click invoke native Win32 `ShowWindow` (`SW_MINIMIZE`, `SW_MAXIMIZE`, `SW_RESTORE`) and `IsZoomed`, ensuring native Windows 11 animations, taskbar click-to-minimize, and Aero Snap.
- **Zero-Jitter Borderless Fullscreen (`F11`)**: Freezes DWM transitions (`DWMWA_TRANSITIONS_FORCEDISABLED`) and `WM_SETREDRAW` during the atomic style + monitor-rect swap, stretches to `monitor_height + 1px` to prevent OpenGL exclusive-fullscreen mode switches (eliminating brightness flashes), notifies `ITaskbarList2::MarkFullscreenWindow`, and compensates for the maximized non-client inset when restoring back to a maximized window.
- **Taskbar Hover Controls & Media Keys**: Directly binds the **`ITaskbarList3`** COM vtable (`ThumbBarSetImageList`, `ThumbBarAddButtons`, `ThumbBarUpdateButtons`) with crisp 16×16 monochrome `HICON` glyphs for Previous / Play-Pause / Next, alongside **Windows SMTC** (`souvlaki`), **Global Media Hotkeys** (`global-hotkey`), and **System Tray** (`tray-icon`).

---

## 5. Build, Testing & CI/CD Pipeline

- **Release Profile (`Cargo.toml`)**: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, plus Windows manifest & icon embedding via `build.rs` (`winresource`).
- **Unit Tests**: DSP soft-limiter ceiling verification, flat-EQ 0 dB unity response verification, and `.lrc` timestamp parsing tests (`cargo test --target x86_64-pc-windows-msvc`).
- **GitHub Actions (`.github/workflows/build.yml`)**:
  - **Branch pushes (`main`) / PRs**: Runs unit tests, builds the optimized MSVC release binary, and uploads a single **`Beats-1.4.4-portable-x64.exe`** artifact for fast testing.
  - **Version tags (`v*`)**: Builds and attaches all three distribution packages to a GitHub Release:
    1. `Beats-<version>-portable-x64.exe` (single-file portable executable)
    2. `Beats-<version>-portable-x64.zip` (portable bundle with `README.md` and `LICENSE`)
    3. `Beats-<version>-setup-x64.exe` (Inno Setup 6 installer built from `installer/Beats.iss`)
