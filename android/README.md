# Beats for Android

**Borderless, audiophile-grade local music player for Android 13–15+ (`arm64-v8a`) — powered by the same native Rust `beats-core` engine as Beats for Windows 11.**

## Highlights

- **100% Native Rust Audio & DSP Core (`beats-core` + `beats-android-ffi`)**
  - Native pure-Rust decoding via `symphonia` + `opus-pure` for **FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, and Opus** (zero FFmpeg bloat in the APK).
  - Lock-free `SpscAudioRing` feeding **Oboe / AAudio** (Shared mode, hardware-native 44.1 / 48 kHz, `PerformanceMode::None`) low-latency output with click-free 25 ms pause ramps, coalesced zero-lag scrubbing, gapless playback, automatic stream-stall watchdog, and configurable crossfade (0–12 s).
  - Real-time **10-Band RBJ Biquad Parametric EQ** (13 presets + Reset Flat + Preamp + Bass Boost) and **ReplayGain Track/Album + Smart LUFS** loudness leveling.
- **Borderless AMOLED Tonal UI & Liquid Glass Navigation (Jetpack Compose)**
  - Edge-to-edge full-screen `#121212` / `#000000` canvas with dynamic cover-art ambient wash extracted via `androidx.palette`.
  - Liquid Glass translucent bottom navigation capsule (`Home`, `Library`, `Search`, `Settings`), animated green 3-bar playing indicators across every track list, long-press song actions, and drag-and-drop queue reordering.
  - Full-screen Now Playing sheet with enlarged swipeable cover art (swipe left/right to skip), legacy Windows Beats vector icons (Shuffle, Repeat, `Zz` Sleep Timer), and integrated tap-to-seek synced lyrics (`LRCLIB` → `Unison` online cascade + `.lrc` sidecars + embedded tags).
- **Deep Android 13–15+ OS Integration**
  - **Media3 `MediaSessionService`** (`BeatsPlaybackService`) with live `SimpleBasePlayer.PositionSupplier`, Binder-safe compressed artwork, lock-screen seek bar, Bluetooth AVRCP, and headset transport controls.
  - **Scoped Storage & SAF Sidecars** (`SafSidecarBridge`): reads embedded artwork plus loose `.jpg`/`.jpeg`/`.png`/`.webp` folder cover art and `.lrc` sidecars via `READ_MEDIA_IMAGES` + persisted Storage Access Framework tree URIs.
  - **Doze-Proof Sleep Timer**: dual-layer `CLOCK_BOOTTIME` (`SystemClock.elapsedRealtime()`) + Rust `SystemTime` watchdog supporting both timed countdowns and `End of current track`.
  - **Mobile Edge-Case Hardening**: `PARTIAL_WAKE_LOCK` held strictly during active playback, delayed AudioFocus for phone/VoIP calls, `ACTION_AUDIO_BECOMING_NOISY`, and `AudioDeviceCallback` Bluetooth/wired route recovery.
- **In-App Self-Updater & Security Posture**
  - `UpdateChecker` tracks `android-v*` GitHub Releases independently of Windows `v*` releases, validates HTTPS GitHub hosts across redirects, verifies APK ZIP headers (`PK\x03\x04`) and file sizes, and installs in-app via `FileProvider`.
  - `allowBackup="false"`, `usesCleartextTraffic="false"`, HTTPS-only `network_security_config.xml`, and R8/ProGuard rules preserving UniFFI/JNA.

## Architecture

```text
crates/beats-core/                  # Shared Rust decoders, RBJ DSP, tested SPSC ring, versioned SQLite library, lyrics, tags
crates/beats-android-ffi/           # UniFFI bridge (libbeats_android_ffi.so)
├── src/lib.rs                      # BeatsCoreHandle, Repeat/Sleep/Queue/Library/Lyrics orchestration
├── src/engine.rs                   # Dedicated decode/DSP worker, coalesced seek, gapless preload, stall watchdog
├── src/oboe_backend.rs             # Oboe / AAudio real-time callback pulling lock-free from SpscAudioRing
└── src/types.rs                    # UniFFI records, enums, and BeatsEventListener callback trait

android/app/src/main/java/com/greendiary/beats/
├── MainActivity.kt                 # Edge-to-edge host, Media3 MediaController binding, SAF folder picker
├── core/
│   ├── BeatsCoreHolder.kt          # Singleton state flows, AudioFocus, WakeLock, Sleep Timer, OOM-safe art cache
│   ├── SafSidecarBridge.kt         # Direct + SAF DocumentFile sidecar art & .lrc resolver
│   └── UpdateChecker.kt            # HTTPS-pinned android-v* GitHub Releases APK self-updater
├── service/
│   └── BeatsPlaybackService.kt     # Media3 MediaSessionService + RustBridgePlayer + notification provider
└── ui/
    ├── theme/BeatsTheme.kt         # Audiophile dark palette & phone-scaled typography
    ├── components/                   # Modular Liquid Glass nav, MiniPlayer, TrackRow, BeatsToastBanner, 3-bar analyzer
    └── screens/                    # Home, Library (+ Detail), Search, Settings, NowPlaying, Queue, Equalizer
```

## Platform Targets & Release Workflow

- **Min SDK**: API 33 (**Android 13**) · **Target / Compile SDK**: API 35 (**Android 15**) · **ABI**: `arm64-v8a`
- **Branch**: `android-app`
- **Release Tags**: `android-v*` (e.g. `android-v1.0.0`), built and published by [`.github/workflows/android-build.yml`](../.github/workflows/android-build.yml) with `make_latest: false` so Windows `v*` releases remain untouched.
