# Beats for Android

**Borderless, audiophile-grade local music player for Android 13–15+ (`arm64-v8a`) — powered by the same native Rust `beats-core` engine as Beats for Windows 11.**

> **Current Release:** `android-v1.0.9` (`versionCode = 10009`) · **Architecture Deep-Dive:** [**`android/ARCHITECTURE.md`**](ARCHITECTURE.md)

## Highlights

- **100% Native Rust Audio & DSP Core (`beats-core` + `beats-android-ffi`)**
  - Pure-Rust decoding via `symphonia` + `opus-pure` for **FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, and Opus**, including streaming Ogg Opus & Ogg Vorbis readers that bypass oversized embedded cover-art tags with zero RAM spikes.
  - Automatic OS fallback decoder (`AndroidMediaCodecBridge` via `MediaExtractor` + `MediaCodec`) for HE-AAC/xHE-AAC, AC-3/E-AC-3, AMR, WMA, and OEM container variants—routed seamlessly through Beats' Rust DSP pipeline.
  - Lock-free `SpscAudioRing` feeding **Oboe / AAudio** (Shared mode, hardware-native 44.1 / 48 kHz) with automatic **`AndroidAudioTrackOutput`** fallback, 25 ms click-free pause ramps, 30 ms per-sample zipper-free gain smoothing, 48-tap Blackman-Harris polyphase resampling, gapless playback, stall watchdog, and configurable crossfade (0–12 s).
  - Real-time **10-Band RBJ Biquad Parametric EQ** (13 presets + Reset Flat + Preamp + Bass Boost + Mono downmix) and **ReplayGain Track/Album + Smart LUFS** loudness leveling.
- **Borderless AMOLED UI, Obsidian Liquid Glass & Zero-Lag Transitions (Jetpack Compose)**
  - Edge-to-edge `#121212` / `#000000` canvas with dynamic `androidx.palette` cover-art ambient wash and Obsidian Liquid Glass bottom navigation capsule (`Home`, `Library`, `Search`, `Settings`).
  - **3-Slot Pinned RAM Cover-Art Window (`Previous / Current / Next`)**: Pre-warms adjacent queue artwork on `Dispatchers.IO`, initializes `TrackArtwork` synchronously on frame 0 (zero placeholder flash), previews the incoming cover during horizontal drags, and transitions via directional `AnimatedContent`.
  - **Smart Queue Drawer**: Auto-focuses the currently playing track on open and track advance without fighting manual scroll or long-press drag-and-drop reordering.
  - Integrated tap-to-seek synced lyrics (`LRCLIB` → `Unison` online cascade + SAF `.lrc` sidecars + embedded tags).
- **Deep Android 13–15+ OS Integration**
  - **Persistent Media3 `MediaSessionService`** (`BeatsPlaybackService`): `android:stopWithTask="false"` keeps paused media notification controls alive across Recents swipes (Spotify-like persistence), and automatic `ACTION_REFRESH_NOTIFICATION` sync restores notification controls when playback resumes after phone/VoIP calls.
  - **Spike-Free Doze-Proof Sleep Timer**: Dual-layer `CLOCK_BOOTTIME` (`SystemClock.elapsedRealtime()`) + Rust `SystemTime` watchdog with a smooth 2.4 s cosine fade-out + 180 ms digital-silence drain before pausing or abandoning audio focus.
  - **Scoped Storage & SAF Sidecars** (`SafSidecarBridge`): Reads embedded artwork plus loose folder art (`.jpg`/`.jpeg`/`.png`/`.webp`) and `.lrc` lyrics via `READ_MEDIA_IMAGES` and persisted Storage Access Framework tree URIs.
- **Backup, Diagnostics, Privacy & Verified Self-Updater**
  - **Portable Backup & Restore** (`BeatsBackupManager`): Schema-validated JSON export/import of settings, EQ presets, favorites, and playlists.
  - **Opt-In Local Diagnostics** (`BeatsDiagnostics`): Bounded 200-event ring buffer and 32 KB crash recorder with automatic cold-start cleanup of exported reports; zero background telemetry.
  - **Verified Self-Updater** (`UpdateChecker`): Isolated to the `github` flavor (`play` flavor omits `REQUEST_INSTALL_PACKAGES`), enforcing HTTPS pinned GitHub hosts, SHA-256 digest match, package/versionCode checks, signing-certificate match against the installed app, and automatic cold-start cleanup of stale downloaded APKs.

## Architecture & Module Map

For complete threading invariants, signal-chain diagrams, AudioFocus state transitions, cache budgets, and security details, read [**`android/ARCHITECTURE.md`**](ARCHITECTURE.md).

```text
crates/beats-core/                  # Shared Rust decoders, 48-tap resampler, RBJ DSP, SPSC ring, SQLite WAL, lyrics, tags
crates/beats-android-ffi/           # UniFFI bridge (libbeats_android_ffi.so)
├── src/lib.rs                      # BeatsCoreHandle, queue/library/lyrics/EQ/volume FFI orchestration
├── src/engine.rs                   # Decode/DSP worker, coalesced seek, gapless preload, stall watchdog
├── src/oboe_backend.rs             # Oboe / AAudio callback + 25 ms pause & 30 ms volume smoothing
└── src/types.rs                    # UniFFI records, enums, and BeatsEventListener callback trait

android/app/src/main/java/com/greendiary/beats/
├── MainActivity.kt                 # Edge-to-edge host, Media3 MediaController binding, SAF picker, navigation
├── core/
│   ├── BeatsCoreHolder.kt          # Singleton StateFlows, AudioFocus, WakeLock, smooth sleep fade, neighbor art prefetch
│   ├── ArtworkRepository.kt        # 24 MB art LRU, 4 MB notif JPEG LRU, 3-slot pinned RAM window, bounded missing-art set
│   ├── AudioFocusStateMachine.kt   # Deterministic transient/call/ducking/resume AudioFocus state machine
│   ├── AndroidAudioTrackOutput.kt  # AudioTrack PCM pull fallback + AudioEffect session broadcast
│   ├── AndroidMediaCodecBridge.kt  # OS MediaExtractor + MediaCodec fallback decoder bridge for Rust
│   ├── SafSidecarBridge.kt         # Direct + SAF DocumentFile sidecar art & .lrc resolver (256-folder cache)
│   ├── BeatsBackupManager.kt       # Schema-validated JSON settings/EQ/favorites/playlists backup & restore
│   ├── BeatsDiagnostics.kt         # 200-event ring buffer, 32 KB crash recorder, opt-in share & auto-cleanup
│   ├── LibraryRepository.kt        # Library query helpers and sorting wrappers
│   ├── SleepTimerController.kt     # CLOCK_BOOTTIME Doze-proof countdown controller
│   └── UpdateChecker.kt            # HTTPS + SHA-256 + signing-cert verified android-v* APK updater & auto-cleanup
├── service/
│   └── BeatsPlaybackService.kt     # Media3 MediaSessionService, paused Recents persistence, post-call notification recovery
└── ui/
    ├── theme/BeatsTheme.kt         # Audiophile dark AMOLED palette & typography
    ├── components/                 # BeatsControls (Obsidian Liquid Glass), PlayerChrome, TrackRow, TrackActionSheet, BeatsFormatting
    └── screens/                    # Home, Library, Search, Settings, NowPlayingSheet, QueueSheet, EqualizerScreen
```

## Platform Targets & Release Workflow

- **Min SDK**: API 33 (**Android 13**) · **Target / Compile SDK**: API 35 (**Android 15**) · **ABI**: `arm64-v8a`
- **Product Flavors**: `github` (includes `REQUEST_INSTALL_PACKAGES` & in-app self-updater) and `play` (strips self-updater permission for Play Store compliance)
- **Branch**: `android-app`
- **Release Tags**: `android-v*` (e.g. `android-v1.0.9`), built and published by [`.github/workflows/android-build.yml`](../.github/workflows/android-build.yml) with `make_latest: false` so Windows `v*` releases remain independent.
