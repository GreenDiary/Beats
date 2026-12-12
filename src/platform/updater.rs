//! Silent, crash-free background auto-updater for Windows 11.
//! Checks GitHub Releases (`GreenDiary/Beats`) when online, downloads the new
//! single-file `Beats-*-portable-x64.exe` with strict size + PE header verification,
//! and atomically swaps the running binary (`Beats.exe` -> `Beats.exe.old`,
//! `Beats.exe.new` -> `Beats.exe`) without interrupting active playback.

use crate::config::APP_VERSION;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const RELEASES_API_URL: &str = "https://api.github.com/repos/GreenDiary/Beats/releases/latest";
const MAX_UPDATE_BYTES: u64 = 100 * 1024 * 1024;

/// Strictly allow only HTTPS downloads from official GitHub Release hosts.
fn is_trusted_github_asset_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    matches!(
        host,
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

/// Parse `"v1.2.3"` or `"1.2.3"` into `(major, minor, patch)`.
fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let core = clean.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_semver(remote), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

fn sibling_path(exe: &Path, suffix: &str) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Remove leftover `.old` / `.new` staging binaries from a previous update on startup.
pub fn cleanup_previous_update() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = fs::remove_file(sibling_path(&exe, ".old"));
    let _ = fs::remove_file(sibling_path(&exe, ".new"));
}

/// Spawn a detached, panic-isolated background thread that silently checks for
/// and stages newer GitHub Releases without disrupting playback.
pub fn spawn_background_updater() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("beats-updater".into())
            .spawn(|| {
                let _ = std::panic::catch_unwind(|| {
                    // Wait 6 seconds so startup and initial audio playback stay instant.
                    std::thread::sleep(Duration::from_secs(6));
                    let _ = check_and_apply_update();
                });
            });
    }
}

#[cfg(windows)]
fn check_and_apply_update() -> Result<(), ()> {
    let exe = std::env::current_exe().map_err(|_| ())?;
    let exe_dir = exe.parent().ok_or(())?;

    // Quick writability check so read-only locations (e.g., locked Program Files) exit cleanly.
    let probe_path = exe_dir.join(".beats_update_probe");
    if fs::File::create(&probe_path).is_err() {
        return Ok(());
    }
    let _ = fs::remove_file(&probe_path);

    let api_client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("Beats/{APP_VERSION}"))
        .build()
        .map_err(|_| ())?;

    let resp = api_client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|_| ())?;
    if !resp.status().is_success() {
        return Ok(());
    }

    let json: serde_json::Value = resp.json().map_err(|_| ())?;
    let tag_name = json.get("tag_name").and_then(|v| v.as_str()).ok_or(())?;
    if !is_newer(tag_name, APP_VERSION) {
        return Ok(());
    }

    let assets = json.get("assets").and_then(|v| v.as_array()).ok_or(())?;
    let asset = assets
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| {
                    let low = n.to_ascii_lowercase();
                    low.contains("portable") && low.ends_with(".exe")
                })
                .unwrap_or(false)
        })
        .ok_or(())?;

    let download_url = asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .ok_or(())?;
    if !is_trusted_github_asset_url(download_url) {
        return Ok(());
    }
    let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    if !(1_000_000..=MAX_UPDATE_BYTES).contains(&expected_size) {
        return Ok(());
    }

    let dl_client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent(format!("Beats/{APP_VERSION}"))
        .build()
        .map_err(|_| ())?;

    let mut dl_resp = dl_client.get(download_url).send().map_err(|_| ())?;
    if !dl_resp.status().is_success() {
        return Ok(());
    }

    let new_path = sibling_path(&exe, ".new");
    let old_path = sibling_path(&exe, ".old");
    let _ = fs::remove_file(&new_path);

    // Stream download in 64 KB chunks; close file handle before any cleanup on error.
    let download_res: Result<(u64, [u8; 2]), ()> = (|| {
        let mut out = fs::File::create(&new_path).map_err(|_| ())?;
        let mut buf = [0u8; 65_536];
        let mut total_written: u64 = 0;
        let mut header = [0u8; 2];
        let mut header_read = 0usize;
        loop {
            let n = dl_resp.read(&mut buf).map_err(|_| ())?;
            if n == 0 {
                break;
            }
            if header_read < 2 {
                let take = (2 - header_read).min(n);
                header[header_read..header_read + take].copy_from_slice(&buf[..take]);
                header_read += take;
            }
            total_written += n as u64;
            if total_written > expected_size {
                return Err(());
            }
            out.write_all(&buf[..n]).map_err(|_| ())?;
        }
        out.flush().map_err(|_| ())?;
        Ok((total_written, header))
    })();

    let Ok((total_written, header)) = download_res else {
        let _ = fs::remove_file(&new_path);
        return Ok(());
    };

    // Strict integrity verification: exact byte count + valid Windows PE ("MZ") signature.
    if total_written != expected_size || &header != b"MZ" {
        let _ = fs::remove_file(&new_path);
        return Ok(());
    }

    // Atomic Windows swap while running: rename active exe -> .old, then .new -> active exe.
    let _ = fs::remove_file(&old_path);
    if fs::rename(&exe, &old_path).is_err() {
        let _ = fs::remove_file(&new_path);
        return Ok(());
    }
    // Retry briefly in case Windows Defender is scanning the freshly written .new binary.
    let mut swapped = false;
    for attempt in 0..3 {
        if fs::rename(&new_path, &exe).is_ok() {
            swapped = true;
            break;
        }
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    if !swapped {
        // Roll back immediately so the executable is never left missing.
        let _ = fs::rename(&old_path, &exe);
        let _ = fs::remove_file(&new_path);
        return Ok(());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer("v1.2.1", "1.2.0"));
        assert!(is_newer("v1.3.0", "1.2.9"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("v1.2.0", "1.2.0"));
        assert!(!is_newer("v1.1.9", "1.2.0"));
        assert!(!is_newer("invalid", "1.2.0"));
    }

    #[test]
    fn validates_github_asset_urls_strictly() {
        assert!(is_trusted_github_asset_url("https://github.com/GreenDiary/Beats/releases/download/v1.2.1/Beats.exe"));
        assert!(is_trusted_github_asset_url("https://objects.githubusercontent.com/some/asset"));
        assert!(!is_trusted_github_asset_url("http://github.com/GreenDiary/Beats/releases/download/v1.2.1/Beats.exe"));
        assert!(!is_trusted_github_asset_url("https://evil.example.com/Beats.exe"));
    }
}
