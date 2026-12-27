//! Re-exports shared Beats configuration from `beats-core`.
//! `APP_VERSION` is declared verbatim here so `.github/workflows/build.yml` tag verification stays intact.
pub const APP_VERSION: &str = "2.0.5";

#[allow(unused_imports)]
pub use beats_core::config::{
    bin_dir, cache_dir, data_dir, default_download_dir, is_audio_ext, set_data_dir, SessionState,
    Settings, APP_ID, APP_NAME, APP_REPO, AUDIO_EXTS,
};
