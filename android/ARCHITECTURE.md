# Beats for Android — Engineering Architecture & Developer Reference (`android-v1.0.9`)

> **Target Platform:** Android 13–15+ (`minSdk = 33`, `targetSdk = 35`, `arm64-v8a`) · **Stack:** Kotlin / Jetpack Compose + Rust (Edition 2021) via UniFFI · **Stable Release:** `android-v1.0.9` (`versionCode = 10009`)  
> **Repository:** [`github.com/GreenDiary/Beats`](https://github.com/GreenDiary/Beats) (`android-app` branch) · **Website:** [`greendiary.github.io/Beats`](https://greendiary.github.io/Beats/)

This document is the canonical engineering blueprint for **Beats for Android**. It details every architectural layer across the shared Rust audio core (`beats-core`), the UniFFI native bridge (`beats-android-ffi`), and the Android Kotlin / Jetpack Compose shell (`android/app`), including threading invariants, audio/DSP signal flow, Media3 lifecycle guarantees, RAM/disk cache budgets, security posture, and release engineering through `android-v1.0.9`.

---

## Table of Contents

1. [Executive Summary & Design Philosophy](#1-executive-summary--design-philosophy)
2. [Repository & Module Tree Map](#2-repository--module-tree-map)
3. [High-Level System Architecture](#3-high-level-system-architecture)
4. [Threading, Concurrency & UniFFI Boundary](#4-threading-concurrency--uniffi-boundary)
5. [Audio Engine, DSP & Fallback Pipelines](#5-audio-engine-dsp--fallback-pipelines)
6. [OS Lifecycle, AudioFocus, Media3 Notification & Sleep Timer](#6-os-lifecycle-audiofocus-media3-notification--sleep-timer)
7. [Artwork Pipeline, Sidecars & Memory Budgets](#7-artwork-pipeline-sidecars--memory-budgets)
8. [Persistence, Backup/Restore, Diagnostics & Self-Updater](#8-persistence-backuprestore-diagnostics--self-updater)
9. [Security, Privacy & Play Protect Posture](#9-security-privacy--play-protect-posture)
10. [CI/CD & Release Pipeline](#10-cicd--release-pipeline)
11. [Architectural Evolution (`android-v1.0.7` – `android-v1.0.9`)](#11-architectural-evolution-android-v107--android-v109)

---

## 1. Executive Summary & Design Philosophy

Beats for Android brings the desktop Rust audio engine to mobile without sacrificing battery life, responsiveness, or local-first privacy:

- **One Native Core, Zero FFmpeg Bloat**: Decoding, resampling, 10-band RBJ biquad EQ, loudness leveling, SQLite library indexing, and lyrics resolution live in shared Rust (`beats-core`). Uncommon OS/OEM codecs (HE-AAC/xHE-AAC, AC-3, WMA, AMR) fall back transparently to Android's built-in `MediaCodec` (`AndroidMediaCodecBridge`), keeping the release APK compact (~15 MB `arm64-v8a`).
- **Real-Time Audio Safety**: The audio callback (`oboe_backend.rs`) never allocates, never acquires mutexes, and never performs I/O. It pulls interleaved stereo floats from a lock-free `SpscAudioRing` with per-sample pause and volume ramping.
- **Mobile-First Resilience**: Designed around real Android lifecycle hazards—Doze mode (`CLOCK_BOOTTIME` sleep timer), phone/VoIP call interruptions (`AudioFocusStateMachine` + automatic post-call notification recovery), Recents swipe while paused (`stopWithTask="false"`), scoped storage (`SafSidecarBridge`), and rapid cover-art swipes (3-slot pinned RAM window).
- **Zero Telemetry & Strict Boundaries**: No analytics SDKs, no cleartext HTTP, no background network polling, and strict bounded budgets on every RAM and disk cache.

---

## 2. Repository & Module Tree Map

```text
crates/beats-core/src/                     # Shared pure-Rust engine (~8,320 LOC)
├── config.rs                              # Settings schema, atomic JSON save, cache_dir(), AUDIO_EXTS
├── audio/
│   ├── decoder.rs                         # Symphonia + opus-pure + StreamingOggOpus/Vorbis + fallback hooks
│   ├── dsp.rs                             # 48-tap Blackman-Harris polyphase resampler, 10-band RBJ EQ, Mono, soft limiter
│   ├── analyzer.rs                        # EBU R128 LUFS loudness & dynamic-range telemetry
│   └── ring.rs                            # Lock-free wait-free SpscAudioRing with generation-tagged flushes
└── library/
    ├── db.rs                              # Versioned SQLite WAL library, 8 Smart Lists, playlists, smart similar scoring
    ├── scanner.rs                         # Incremental folder scanner with mtime diffing
    ├── tags.rs                            # Embedded metadata & artwork extractor
    └── lyrics.rs                          # Embedded, .lrc sidecar, local cache, and LRCLIB -> Unison online cascade

crates/beats-android-ffi/src/              # UniFFI native bridge (~3,130 LOC)
├── lib.rs                                 # BeatsCoreHandle: thread-safe FFI API, poisoned-mutex recovery, event fanout
├── engine.rs                              # Dedicated decode/DSP worker, coalesced seek, gapless preload, stall watchdog
├── oboe_backend.rs                        # Oboe/AAudio callback + AudioPullState (25 ms pause & 30 ms volume smoothing)
└── types.rs                               # UniFFI records/enums (FfiTrack, FfiPlaybackSnapshot, FfiSleepMode, etc.)

android/app/src/main/java/com/greendiary/beats/   # Kotlin / Jetpack Compose shell (~8,780 LOC)
├── MainActivity.kt                        # Edge-to-edge host, MediaController binding, SAF picker, bottom-nav host
├── service/
│   └── BeatsPlaybackService.kt            # Media3 MediaSessionService, RustBridgePlayer, persistent notifications
├── core/
│   ├── BeatsCoreHolder.kt                 # Singleton StateFlow hub, AudioFocus, WakeLock, smooth sleep fade, prefetch
│   ├── ArtworkRepository.kt               # 24 MB art LRU, 4 MB notif JPEG LRU, 3-slot pinned RAM window
│   ├── AudioFocusStateMachine.kt          # Pure-Kotlin state machine for focus gain/loss/ducking/delayed call focus
│   ├── AndroidAudioTrackOutput.kt         # AudioTrack PCM pull fallback + AudioEffect session broadcast
│   ├── AndroidMediaCodecBridge.kt         # MediaExtractor + MediaCodec fallback decoder bridged into Rust
│   ├── SafSidecarBridge.kt                # Direct FS + SAF DocumentFile sidecar art & .lrc resolver
│   ├── BeatsBackupManager.kt              # Schema-validated JSON backup/restore (settings, EQ, favorites, playlists)
│   ├── BeatsDiagnostics.kt                # Bounded 200-event ring buffer, 32 KB crash recorder, opt-in export
│   ├── LibraryRepository.kt               # Typed library queries & sorting
│   ├── SleepTimerController.kt            # CLOCK_BOOTTIME Doze-proof countdown tracker
│   └── UpdateChecker.kt                   # HTTPS + SHA-256 + signing-cert verified android-v* APK self-updater
└── ui/
    ├── theme/BeatsTheme.kt                # AMOLED tonal palette (VoidBlack, SignalGreen, Chalk, Ash)
    ├── components/
    │   ├── BeatsControls.kt               # Obsidian Liquid Glass BeatsBottomNav, BeatsPill, interactive controls
    │   ├── PlayerChrome.kt                # MiniPlayer bar & animated 3-bar equalizer indicator
    │   ├── TrackRow.kt                    # Virtualized track row & zero-flash synchronous TrackArtwork
    │   ├── TrackActionSheet.kt            # Long-press track action bottom sheet
    │   └── BeatsFormatting.kt             # Duration, bitrate, and codec badge formatting
    └── screens/
        ├── HomeScreen.kt                  # Quick-mix shortcuts, Recently Played, Discovery Mix
        ├── LibraryScreen.kt               # Songs, Albums, Artists, Folders, Playlists, 8 Smart Lists
        ├── SearchScreen.kt                # Instant global search with active-page focus gating
        ├── NowPlayingSheet.kt             # Full-screen player, live neighbor-peek swipe, AnimatedContent art, lyrics
        ├── QueueSheet.kt                  # Auto-focused queue drawer with long-press drag-to-reorder
        ├── EqualizerScreen.kt             # 10-band EQ sliders, 13 presets, Preamp, Bass Boost, Mono toggle
        └── SettingsScreen.kt              # Folders, Audio, Lyrics, Backup/Restore, Diagnostics, Self-Updater
```

---

## 3. High-Level System Architecture

```text
┌────────────────────────────────────────────────────────────────────────────┐
│                      Jetpack Compose UI (Main Thread)                      │
│  Home · Library · Search · Settings · NowPlayingSheet · QueueSheet · EQ    │
└───────────────────────────────┬────────────────────────────────────────────┘
                                │ collects StateFlows / dispatches commands
┌───────────────────────────────▼────────────────────────────────────────────┐
│                      BeatsCoreHolder (Singleton Hub)                       │
│  StateFlows · AudioFocusStateMachine · WakeLock · SleepTimer · Prefetch    │
│  ArtworkRepository (24 MB LRU + 3-slot RAM window) · SafSidecarBridge      │
└──────────────┬──────────────────────────────────────────┬──────────────────┘
               │ UniFFI calls & BeatsEventListener        │ state & media sync
┌──────────────▼───────────────────────┐   ┌──────────────▼──────────────────┐
│  beats-android-ffi (Rust Native)     │   │  BeatsPlaybackService (Media3)  │
│  BeatsCoreHandle -> Decode/DSP Thread│   │  MediaSessionService +          │
│  -> SpscAudioRing (lock-free PCM)    │   │  RustBridgePlayer +             │
│  -> Oboe/AAudio OR AudioTrack Pull   │   │  DefaultMediaNotificationProv.  │
│  <- AndroidMediaCodecBridge (fallback│   └─────────────────────────────────┘
└──────────────────────────────────────┘
```

---

## 4. Threading, Concurrency & UniFFI Boundary

| Thread / Dispatcher | Owner | Responsibilities | Strict Rules |
| :--- | :--- | :--- | :--- |
| **Main / UI Thread** | Compose + `BeatsPlaybackService` | UI composition, `StateFlow` collection, `SimpleBasePlayer.invalidateState()`, O(1) `getCachedBitmap()` lookup | Never run disk I/O, SQLite, bitmap decoding, or network calls on Main. |
| **`Dispatchers.IO` (`scope`)** | `BeatsCoreHolder`, `ArtworkRepository`, `UpdateChecker` | Parallel neighbor artwork decoding, SAF sidecar reads, lyrics fetch, cold-start cache cleanup, APK download | Deduplicated via `prefetchInFlight` / `notifArtInFlight`; bounded RAM caps. |
| **Single-Threaded `coreWriteScope`** | `BeatsCoreHolder` | Serialized session saves (`saveSession()`) and library mutations | Prevents concurrent SQLite write contention and out-of-order session commits. |
| **Rust Decode / DSP Worker** | `crates/beats-android-ffi/src/engine.rs` | File decoding, 48-tap resampling, 10-band RBJ EQ, ReplayGain/LUFS, gapless preload, coalesced seeks | Pushes stereo float frames into `SpscAudioRing`; never blocks the Oboe callback. |
| **Oboe / AAudio Real-Time Callback** | `crates/beats-android-ffi/src/oboe_backend.rs` | Pulls PCM from `SpscAudioRing`, applies 25 ms pause ramp & 30 ms `current_vol` gain ramp, writes hardware buffer | **Wait-free & lock-free**: zero heap allocations, zero mutexes, zero syscalls. |

### UniFFI Safety Invariants
- **Poisoned-Mutex Recovery**: `BeatsCoreHandle::lock_state()` recovers cleanly from poisoned mutexes instead of cascading panics across the FFI boundary (verified by `tests::poisoned_mutex_recovers_cleanly`).
- **Pending Transport Queue**: If a Bluetooth/headset or notification command arrives before async Rust core initialization finishes, `BeatsCoreHolder` queues it and drains it immediately after `restoreSession()`.

---

## 5. Audio Engine, DSP & Fallback Pipelines

### 5.1 Decoding & OS Fallback
1. **Native Pure-Rust Path (`beats-core/src/audio/decoder.rs`)**: Handles FLAC, ALAC, WAV, AIFF, MP3, AAC-LC/M4A, Ogg/WebM/MP4 Opus (`opus-pure`), and Ogg Vorbis (`StreamingOggOpusDecoder` and `StreamingOggVorbisDecoder` skip arbitrarily large embedded artwork tags without RAM spikes).
2. **OS Codec Fallback (`AndroidMediaCodecBridge.kt`)**: When Symphonia encounters an unsupported codec or container (HE-AAC/xHE-AAC, AC-3/E-AC-3, AMR, WMA, 3GP), Rust invokes the Kotlin `AndroidMediaDecoderBridge` callback, which decodes PCM via Android's `MediaExtractor` + `MediaCodec` and feeds samples back into the exact same Rust DSP pipeline.

### 5.2 DSP Chain (`beats-core/src/audio/dsp.rs`)
- **Resampler**: 48-tap / 128-phase Blackman-Harris windowed-sinc polyphase resampler (`-110.3 dB` ultrasonic alias rejection, zero per-chunk heap allocations).
- **Parametric EQ & Dynamics**: 10-band RBJ biquad EQ (13 presets + Reset Flat), Preamp, Bass Boost, optional Mono downmix (`FfiAudioSettings.mono`), ReplayGain Track/Album + Smart LUFS leveling, and an optional transparent soft limiter (engaged only when positive EQ/preamp boost is active).

### 5.3 Real-Time Output & Zipper-Free Gain Smoothing (`oboe_backend.rs`)
- **Primary Output**: Oboe / AAudio in Shared mode (`PerformanceMode::None`, hardware-native 44.1 / 48 kHz) with automatic stream-stall watchdog and route-change recovery (`AudioDeviceCallback`).
- **Fallback Output (`AndroidAudioTrackOutput.kt`)**: Pulls TPDF-dithered 16-bit PCM via `AudioPullState::pull_pcm_i16_le()` and broadcasts `ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION` / `CLOSE` for system equalizer compatibility.
- **Dual Per-Sample Ramps**:
  - `fade_gain` (25 ms linear ramp): Eliminates DC clicks on play/pause transitions.
  - `current_vol` (30 ms per-sample ramp toward `target_vol = volume * duck_factor`): Eliminates zipper noise and OEM AGC/Dolby volume spikes during ducking and sleep-timer fade-outs (verified by `pull_pcm_i16_smoothly_ramps_volume_without_spike`).

---

## 6. OS Lifecycle, AudioFocus, Media3 Notification & Sleep Timer

### 6.1 Persistent Media3 Notification Across Recents Swipe
- `AndroidManifest.xml` sets `android:stopWithTask="false"` on `BeatsPlaybackService`.
- `BeatsPlaybackService.onTaskRemoved()` saves the session asynchronously and checks `BeatsCoreHolder.playback.value.currentTrack`:
  - If no track is loaded, it stops cleanly (`stopSelf()` + `super.onTaskRemoved()`).
  - If a track is loaded (even while **paused**), it skips `super.onTaskRemoved()` (which in Media3 tears down paused services) and calls `refreshNotificationNow(startInForegroundRequired = snap.isPlaying)`, keeping media controls persistent in the shade like Spotify.

### 6.2 Post-Call AudioFocus & Notification Recovery
- `AudioFocusStateMachine.kt` tracks transient losses (`AUDIOFOCUS_LOSS_TRANSIENT` during incoming calls), ducking (`AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK`), and delayed focus (`setAcceptsDelayedFocusGain(true)`).
- When a phone call ends and Android delivers `AUDIOFOCUS_GAIN`:
  1. `BeatsCoreHolder` cancels any active sleep fade, restores unity gain, and calls `core.play()`.
  2. Both `onPlaybackChanged` (`false -> true` edge) and a 120 ms post-resume safety check invoke `BeatsPlaybackService.ensureNotificationActive(appContext, isPlaying = true)`.
  3. `BeatsPlaybackService` calls `refreshNotificationNow(startInForegroundRequired = true)` directly on `activeInstance` (or starts via `ACTION_REFRESH_NOTIFICATION` + `EXTRA_EXPECT_FOREGROUND`, strictly guarded against Android 12+ `ForegroundServiceDidNotStartInTimeException`), bringing the media notification back immediately.

### 6.3 Spike-Free Doze-Proof Sleep Timer
- `SleepTimerController.kt` anchors countdowns to `SystemClock.elapsedRealtime()` (`CLOCK_BOOTTIME`), immune to Android Doze clock drift, paired with Rust `EndOfTrack` handling.
- When a timed countdown expires, `BeatsCoreHolder.triggerSmoothSleepTimerPause()` executes:
  1. **2.4 s cosine fade-out**: 40 × 60 ms steps from `1.0 -> 0.0` via `core.setPlaybackVolume(vol)` (each step smoothed per-sample by Rust's 30 ms `current_vol` ramp).
  2. **180 ms silent drain**: Forces `0.0f` digital silence through the Oboe/AudioTrack buffer before `pause()` and `abandonAudioFocus()`, preventing OEM audio post-processing/AGC from spiking on stream release.
  3. **Silent unity restore**: Waits 80 ms after pause before restoring `1.0f` (also applied on manual mid-fade pause). Any user playback action (`play`, `nextTrack`, `prevTrack`, `playTrackList`, `setSleepTimer`, or focus resume) cancels the fade job immediately and restores `1.0f`.

---

## 7. Artwork Pipeline, Sidecars & Memory Budgets

| Cache / Structure | Location | Budget / Cap | Eviction / Lifecycle |
| :--- | :--- | :--- | :--- |
| `artCache` | `ArtworkRepository.kt` | **24 MB** (`LruCache<Long, Bitmap>`, max 1024px) | Automatic LRU eviction by `byteCount / 1024` |
| `notifArtCache` | `ArtworkRepository.kt` | **4 MB** (`LruCache<Long, ByteArray>`, 512px JPEG) | Binder-safe (<256 KB raw or 85% JPEG); LRU eviction |
| `pinnedNeighbors` | `ArtworkRepository.kt` | **3 Bitmaps** (`Previous / Current / Next`) | Guarded by `@Volatile pinnedWindow`; immune to `artCache` LRU eviction; stale keys pruned immediately |
| `missingArt` | `ArtworkRepository.kt` | **2,048 track IDs** | Cleared on overflow or library rescan / SAF registration |
| `dirListingCache` | `SafSidecarBridge.kt` | **256 folders** | Cleared on overflow or SAF folder register/unregister |
| `events` ring buffer | `BeatsDiagnostics.kt` | **200 events** (≤512 chars each) | FIFO ring buffer (~20–30 KB max RAM) |
| `last_crash.txt` | `cacheDir/diagnostics/` | **32 KB** (single overwritten file) | Overwritten on uncaught exception |
| `beats-diagnostics.txt` | `cacheDir/diagnostics/` | Temporary export file | Deleted automatically on next cold startup |
| `beats-update.apk` | `cacheDir/updates/` | Temporary download (≤150 MB) | Deleted automatically on next cold startup |

### Zero-Flash Cover-Art Swiping
1. **Automatic Pre-Warming**: `BeatsCoreHolder.prefetchAdjacentArtwork()` resolves `[current, next, previous]` (respecting `FfiRepeatMode.ALL` wrap-around) and decodes them in parallel on `Dispatchers.IO` on every track change, queue change, repeat-mode toggle, `syncFromCore()`, and startup session restore.
2. **Frame-0 Synchronous Hit**: `TrackArtwork` (`TrackRow.kt`) initializes `mutableStateOf(trackId?.let { BeatsCoreHolder.getCachedCoverBitmap(it) })` synchronously on composition instead of `null`, eliminating the grey vinyl placeholder flash across Now Playing and track lists.
3. **Fluid Swipe Stage (`NowPlayingSheet.kt`)**: Horizontal drags reveal the pre-warmed adjacent neighbor peeking behind the active cover from RAM; releasing past `84.dp` glides the outgoing cover outward into a directional `AnimatedContent` transition (`slide + fade + scale`, `SizeTransform(clip = false)` to keep the `26.dp` shadow unclipped), with `swipeDirection` auto-resetting to forward (`+1`) after 320 ms so natural end-of-track auto-advances always animate forward.

---

## 8. Persistence, Backup/Restore, Diagnostics & Self-Updater

- **SQLite WAL Library (`beats-core/src/library/db.rs`)**: Stored under `appContext.filesDir`, configured with `PRAGMA cache_size=-512`, versioned migrations, 8 Smart Lists, custom playlists, and play-count/favorite tracking.
- **Portable Backup & Restore (`BeatsBackupManager.kt`)**: Exports/imports JSON backups containing audio settings, EQ presets, favorites, and playlists with schema validation, numeric clamping, and case-insensitive playlist merging (verified by `BeatsBackupManagerTest.kt`).
- **Diagnostics (`BeatsDiagnostics.kt`)**: Zero-telemetry local crash recorder and 200-event ring buffer; exported only when the user taps *Export Diagnostics* in Settings (file paths redacted to basenames in `AndroidMediaCodecBridge.kt`), with stale export files auto-deleted on next cold start.
- **Self-Updater (`UpdateChecker.kt`)**: Available only in the `github` flavor (`BuildConfig.ENABLE_SELF_UPDATER = true`). Queries `android-v*` GitHub Releases, validates HTTPS hosts across every redirect hop, enforces ZIP magic bytes (`PK`), exact file size, SHA-256 digest match, matching package name, strictly higher `versionCode`, and matching APK signing certificate via `PackageManager.GET_SIGNING_CERTIFICATES` before invoking `FileProvider` install. Stale downloaded APKs in `cacheDir/updates/` are automatically purged on cold startup.

---

## 9. Security, Privacy & Play Protect Posture

- **Network Hardening**: `android:usesCleartextTraffic="false"` and `res/xml/network_security_config.xml` (`cleartextTrafficPermitted="false"`, system trust anchors only).
- **Storage & IPC Hardening**: `android:allowBackup="false"`, `android:fullBackupContent="false"`, `PendingIntent.FLAG_IMMUTABLE` on notification intents, `FileProvider` (`exported="false"`) scoped strictly to `cacheDir/updates/` and `cacheDir/diagnostics/`.
- **MediaSession Access Control**: `BeatsPlaybackService.onConnect()` grants full commands only to self, `Process.SYSTEM_UID`, `isMediaNotificationController`, and `isAutoCompanionController`, restricting third-party controllers to basic playback/metadata commands.
- **Flavor Separation for Play Store**: `android/app/src/github/AndroidManifest.xml` isolates `REQUEST_INSTALL_PACKAGES` to GitHub sideload builds; the `play` product flavor omits it entirely.
- **Release Shrinking**: `isMinifyEnabled = true` and `isShrinkResources = true` with R8/ProGuard rules preserving UniFFI/JNA bindings.

---

## 10. CI/CD & Release Pipeline

`.github/workflows/android-build.yml` triggers on `android-v*` tags:
1. Runs Rust unit tests (`cargo test -p beats-android-ffi --lib` and `beats-core` tests) and Android JVM unit tests (`./gradlew testGithubDebugUnitTest`).
2. Cross-compiles `beats-android-ffi` for `aarch64-linux-android` via `cargo-ndk` and generates Kotlin UniFFI bindings.
3. Builds and signs the `githubRelease` APK using repository keystore secrets (`RELEASE_KEYSTORE_*`), computes its SHA-256 digest, and publishes a GitHub Release with `make_latest: false` so Windows `v*` releases stay independent.

---

## 11. Architectural Evolution (`android-v1.0.7` – `android-v1.0.9`)

- **`android-v1.0.8`**: Added `BeatsBackupManager` (JSON backup/restore + unit tests), `Mono` audio toggle in Equalizer/FFI, native streaming Ogg Vorbis & Opus decoder hardening (`decoder.rs`), search focus gating (`canFocus = isActive`), and programmatic navigation / `CancellationException` guards in `MainActivity.kt`.
- **`android-v1.0.9`**:
  - Persistent paused media notification across Recents swipe (`android:stopWithTask="false"` + `BeatsPlaybackService.onTaskRemoved()`).
  - Automatic post-call notification recovery (`ACTION_REFRESH_NOTIFICATION`, `EXTRA_EXPECT_FOREGROUND`, `AUDIOFOCUS_GAIN` + `onPlaybackChanged` sync).
  - Auto-focused Queue drawer (`QueueSheet.kt`) with `currentTrack.id` fallback and non-intrusive scroll tracking.
  - Spike-free sleep timer pause (30 ms Rust `current_vol` smoothing + 2.4 s cosine fade-out + 180 ms silent drain).
  - 3-slot pinned RAM cover-art window (`ArtworkRepository.kt`), zero-flash `TrackArtwork` (`TrackRow.kt`), live neighbor peek and directional `AnimatedContent` transitions (`NowPlayingSheet.kt`).
  - Automatic cold-start cleanup of stale downloaded APKs and exported diagnostics, bounded `missingArt` cache (2,048 cap), and filename-only diagnostics redaction.
