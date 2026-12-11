# Beats

**Pure-black AMOLED, lossless-friendly desktop music player for Windows 11 — written in Rust.**

Built with `egui`/`eframe`, `rodio` + `symphonia`, `rustfft`, `rusqlite`, and `lofty`. Designed for OLED/AMOLED displays with a `#000000` canvas, `#FFFFFF` primary accents, `1px` crisp dividers, and a minimal `#D71921` signature hardware dot inspired by Nothing OS.

## Features

- **Audio & DSP Engine**: Native multi-format playback (`symphonia` — FLAC, MP3, WAV, OGG/Vorbis, AAC/M4A, ALAC, AIFF, Opus/WebM/MKV; plus `ffmpeg` pipe fallback for WMA/APE/WavPack/DSF and live streams), gapless transitions, crossfade, pause/seek fades, 10-band RBJ biquad EQ with 14 presets + custom presets, preamp, bass boost, stereo width, balance, mono, channel swap, soft limiter, ReplayGain/smart loudness leveling, and output device selection (with a clean `AudioBackend` trait hook for future WASAPI Exclusive mode).
- **Real-Time Audio Analyzer & Visualizers**: 4096-point FFT 56-band spectrum, L/R RMS & peak meters, EBU R128 / ITU-R BS.1770 LUFS (momentary, short-term, integrated), dynamic range (DR), and 5 monochrome + red visualizers (Bars, Mirror, Flow, Radial, Scope).
- **Lyrics**: Synced `.lrc` sidecars, embedded lyrics tags, automatic LRCLIB lookup, online search & preview dialog, click-to-seek, adjustable size/alignment/offset, and one-click **Fetch all lyrics** for your entire library.
- **Streaming, Playlists & Downloads**: YouTube Music search/streaming and YouTube/Spotify playlist import & sync via external `yt-dlp` (+ `ffmpeg` for transcoding), with an in-app one-click `yt-dlp.exe` downloader, 3-worker download queue, automatic tagging with artwork, and stream-to-local replacement preserving play counts and favorites.
- **Library & Tag Editor**: SQLite WAL library (`%APPDATA%\Beats\library.db`), watched folders with automatic rescans, 8 smart lists, M3U/M3U8 import & export, instant search, and a full batch Tag Editor (artwork drop/paste/iTunes search, auto-number, title case, tags ↔ filename, rename files).
- **Windows 11 Integration**: Native dark frame & rounded corners, global media keys, system tray controls, sleep timer, session resume, Mini Player (`Ctrl+M`), Small Player (`Ctrl+Shift+M`), and Immersive Now Playing (`F11`).

## Building

Push to `https://github.com/GreenDiary/Beats` to build automatically via GitHub Actions (`.github/workflows/build.yml`), or build locally on Windows 11:

```powershell
cargo build --release --target x86_64-pc-windows-msvc
```

Optional runtime tools for streaming/downloads (auto-detected on `PATH` or in `%APPDATA%\Beats\bin\`):
- `yt-dlp.exe` (can also be downloaded directly from **Settings → Streaming**)
- `ffmpeg.exe` (`winget install Gyan.FFmpeg`)
