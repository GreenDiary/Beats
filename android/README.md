# Beats for Android

**Borderless, audiophile-grade local music player for Android 13–15+ (`arm64-v8a`) — powered by the same native Rust `beats-core` engine as Beats for Windows 11.**

## Highlights

- **100% Native Rust Audio & DSP Core (`beats-core` + `beats-android-ffi`)**
  - Native pure-Rust decoding via `symphonia` + `opus-pure` for **FLAC, ALAC, WAV, AIFF, MP3, AAC/M4A, OGG/Vorbis, and Opus** (zero FFmpeg bloat in the APK).
  - Lock-free `SpscAudioRing` feeding **Oboe / AAudio** low-latency output with click-free 25 ms pause ramps, coalesced zero-lag scrubbing, gapless playback, and configurable crossfade (0–12 s).
  - Real-time **10-Band RBJ Biquad Parametric EQ** (13 presets + Reset Flat + Preamp + Bass Boost) and **ReplayGain Track/Album + Smart LUFS** loudness leveling.
- **Borderless AMOLED Tonal UI & Liquid Glass Navigation (Jetpack Compose)**
  - Edge-to-edge full-screen `#121212` / `#000000` canvas with dynamic cover-art ambient wash extracted via `androidx.palette`.
  - Liquid Glass translucent bottom navigation capsule (`Home`, `Library`, `Search`, `Settings`), animated green 3-bar playing indicators across every track list, and a full-screen Now Playing sheet with integrated tap-to-seek synced lyrics (`LRCLIB` + `Unison` + `.lrc` sidecars) and legacy `Zz` Sleep Timer.
- **Deep Android 13–15+ OS Integration**
  - **Media3 `MediaSessionService`** (`BeatsPlaybackService`) with live `SimpleBasePlayer.PositionSupplier`, Binder-safe compressed artwork, lock-screen seek bar, Bluetooth AVRCP, and headset transport controls.
  - **Scoped Storage & SAF Sidecars** (`SafSidecarBridge`): reads embedded artwork plus loose `.jpg`/`.jpeg`/`.png`/`.webp` folder cover art and `.lrc` sidecars via `READ_MEDIA_IMAGES` + persisted Storage Access Framework tree URIs.
  - **Doze-Proof Sleep Timer**: dual-layer `CLOCK_BOOTTIME` (`SystemClock.elapsedRealtime()`) + Rust `SystemTime` watchdog supporting both timed countdowns and `End of current track`.
  - **Mobile Edge-Case Hardening**: `PARTIAL_WAKE_LOCK` held strictly during active playback, delayed AudioFocus for phone/VoIP calls, `ACTION_AUDIO_BECOMING_NOISY`, and `AudioDeviceCallback` Bluetooth/wired route recovery.
- **Security Posture**
  - `allowBackup="false"`, `usesCleartextTraffic="false"`, HTTPS-only `network_security_config.xml`, strict GitHub host allowlist (`api.github.com` / `github.com`) with no open redirects and bounded response size in `UpdateChecker`, and R8/ProGuard rules preserving UniFFI/JNA.

## Architecture

```text
crates/beats-core/                  # Shared Rust audio decoders, RBJ DSP, SQLite library, lyrics, tags
crates/beats-android-ffi/           # UniFFI bridge (libbeats_android_ffi.so)
├── src/lib.rs                      # BeatsCoreHandle (62 FFI methods), Repeat/Sleep/Queue/Library orchestration
├── src/engine.rs                   # Dedicated decode/DSP worker, coalesced seek, gapless preload
├── src/oboe_backend.rs             # Oboe / AAudio real-time callback pulling lock-free from SpscAudioRing
└── src/types.rs                    # UniFFI records, enums, and BeatsEventListener callback trait

android/app/src/main/java/com/greendiary/beats/
├── MainActivity.kt                 # Edge-to-edge host, Media3 MediaController binding, SAF folder picker
├── core/
│   ├── BeatsCoreHolder.kt          # Singleton state flows, AudioFocus, WakeLock, Sleep Timer, OOM-safe art cache
│   ├── SafSidecarBridge.kt         # Direct + SAF DocumentFile sidecar art (.jpg/.png/.jpeg/.webp) & .lrc resolver
│   └── UpdateChecker.kt            # HTTPS-pinned GitHub Releases update checker
├── service/
│   └── BeatsPlaybackService.kt     # Media3 MediaSessionService + RustBridgePlayer + notification provider
└── ui/
    ├── theme/BeatsTheme.kt         # Audiophile dark palette & phone-scaled typography
    ├── components/BeatsComponents.kt # Borderless surface, Liquid Glass nav, MiniPlayer, TrackRow, 3-bar analyzer
    └── screens/                    # Home, Library (+ Detail), Search, Settings, NowPlaying, Queue, Equalizer
```

## Platform Targets & Build

- **Min SDK**: API 33 (**Android 13**)
- **Target / Compile SDK**: API 35 (**Android 15**)
- **ABI**: `arm64-v8a` (`aarch64-linux-android`)
- **CI Workflow**: [`.github/workflows/android-build.yml`](../.github/workflows/android-build.yml) compiles `libbeats_android_ffi.so` via `cargo-ndk`, generates Kotlin UniFFI bindings, and builds the APK via Gradle 8.11.1 + JDK 17.
