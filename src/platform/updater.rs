//! Background & on-demand auto-updater for Windows 11.
//! - Writable installs (Portable EXE or per-user %LOCALAPPDATA%\Programs\Beats):
//!   downloads `Beats-*-portable-x64.exe`, verifies exact byte count + PE ("MZ") header,
//!   atomically swaps `Beats.exe` -> `Beats.exe.old`, `Beats.exe.new` -> `Beats.exe`, and
//!   surfaces a one-click "Restart to Apply" button in About.
//! - Read-only installs (e.g., `C:\Program Files\Beats` installed for All Users):
//!   downloads `Beats-*-setup-x64.exe` into `%TEMP%`, verifies exact size + PE header,
//!   and surfaces a one-click "Install Update" button that launches Inno Setup via
//!   ShellExecute (handling UAC elevation and updating Windows Installed Apps metadata).

use crate::config::APP_VERSION;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
use std::io::{Read, Write};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
const RELEASES_API_URL: &str = "https://api.github.com/repos/GreenDiary/Beats/releases/latest";
#[cfg(windows)]
const MAX_UPDATE_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Downloading(String),
    ReadyToRestart(String),
    InstallerReady { version: String, path: PathBuf },
    Failed(String),
}

static UPDATE_STATUS: OnceLock<Mutex<UpdateStatus>> = OnceLock::new();
#[cfg(windows)]
static CHECK_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn status_cell() -> &'static Mutex<UpdateStatus> {
    UPDATE_STATUS.get_or_init(|| Mutex::new(UpdateStatus::Idle))
}

pub fn current_status() -> UpdateStatus {
    status_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or(UpdateStatus::Idle)
}

#[cfg(windows)]
fn set_status(st: UpdateStatus) {
    if let Ok(mut g) = status_cell().lock() {
        *g = st;
    }
}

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

/// Spawn a detached, panic-isolated background thread that checks for GitHub Releases
/// 6 seconds after startup and every 6 hours while running.
pub fn spawn_background_updater() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("beats-updater".into())
            .spawn(|| {
                let _ = std::panic::catch_unwind(|| {
                    std::thread::sleep(Duration::from_secs(6));
                    loop {
                        match current_status() {
                            UpdateStatus::ReadyToRestart(_) | UpdateStatus::InstallerReady { .. } => {
                                break;
                            }
                            _ => {}
                        }
                        run_update_check(false);
                        std::thread::sleep(Duration::from_secs(6 * 3600));
                    }
                });
            });
    }
}

/// Trigger an immediate on-demand update check from the About page.
pub fn trigger_manual_check() {
    #[cfg(windows)]
    {
        match current_status() {
            UpdateStatus::ReadyToRestart(_) | UpdateStatus::InstallerReady { .. } => return,
            _ => {}
        }
        let _ = std::thread::Builder::new()
            .name("beats-updater-manual".into())
            .spawn(|| {
                let _ = std::panic::catch_unwind(|| {
                    run_update_check(true);
                });
            });
    }
}

/// Relaunch the newly swapped `Beats.exe` and exit the current process.
pub fn restart_into_updated_app() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed to locate executable: {e}"))?;
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Failed to relaunch Beats: {e}"))?;
    std::process::exit(0);
}

/// Launch the downloaded Inno Setup installer via ShellExecute (handles UAC elevation)
/// and exit the current process so the installer can replace `Beats.exe` cleanly.
pub fn launch_installer_and_exit(installer_path: &Path) -> Result<(), String> {
    open::that(installer_path).map_err(|e| format!("Failed to launch installer: {e}"))?;
    std::process::exit(0);
}

#[cfg(windows)]
fn run_update_check(manual: bool) {
    if CHECK_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    if manual {
        set_status(UpdateStatus::Checking);
    }
    let res = check_and_apply_update(manual);
    if let Err(msg) = res {
        if manual {
            set_status(UpdateStatus::Failed(msg));
        } else {
            set_status(UpdateStatus::Idle);
        }
    }
    CHECK_IN_FLIGHT.store(false, Ordering::SeqCst);
}

#[cfg(windows)]
fn download_verified_pe(url: &str, expected_size: u64, dest: &Path) -> Result<(), String> {
    if !is_trusted_github_asset_url(url) {
        return Err("Untrusted download host".into());
    }
    if !(1_000_000..=MAX_UPDATE_BYTES).contains(&expected_size) {
        return Err("Unexpected update file size".into());
    }

    let dl_client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("Beats/{APP_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut dl_resp = dl_client
        .get(url)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?;
    if !dl_resp.status().is_success() {
        return Err(format!("Download HTTP {}", dl_resp.status()));
    }

    let _ = fs::remove_file(dest);
    let download_res: Result<(u64, [u8; 2]), String> = (|| {
        let mut out = fs::File::create(dest).map_err(|e| format!("Create file failed: {e}"))?;
        let mut buf = [0u8; 65_536];
        let mut total_written: u64 = 0;
        let mut header = [0u8; 2];
        let mut header_read = 0usize;
        loop {
            let n = dl_resp.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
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
                return Err("Downloaded size exceeded expected asset size".into());
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Write error: {e}"))?;
        }
        out.flush().map_err(|e| format!("Flush error: {e}"))?;
        Ok((total_written, header))
    })();

    match download_res {
        Ok((total_written, header)) if total_written == expected_size && &header == b"MZ" => Ok(()),
        Ok(_) => {
            let _ = fs::remove_file(dest);
            Err("Downloaded file failed integrity verification".into())
        }
        Err(e) => {
            let _ = fs::remove_file(dest);
            Err(e)
        }
    }
}

#[cfg(windows)]
fn check_and_apply_update(manual: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let exe_dir = exe.parent().ok_or_else(|| "Missing exe parent dir".to_string())?;

    let api_client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("Beats/{APP_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = api_client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("GitHub check failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }

    let json: serde_json::Value = resp
        .json()
        .map_err(|e| format!("Invalid GitHub JSON: {e}"))?;
    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing tag_name in release".to_string())?;
    if !is_newer(tag_name, APP_VERSION) {
        if manual {
            set_status(UpdateStatus::UpToDate);
        }
        return Ok(());
    }

    let assets = json
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Release has no assets".to_string())?;

    // Probe whether the install directory is writable (portable / per-user install)
    // or protected (e.g., C:\Program Files\Beats).
    let probe_path = exe_dir.join(".beats_update_probe");
    let dir_writable = if fs::File::create(&probe_path).is_ok() {
        let _ = fs::remove_file(&probe_path);
        true
    } else {
        false
    };

    if dir_writable {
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
            .ok_or_else(|| "Portable EXE asset not found in release".to_string())?;

        let download_url = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing asset download URL".to_string())?;
        let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);

        set_status(UpdateStatus::Downloading(tag_name.to_string()));
        let new_path = sibling_path(&exe, ".new");
        let old_path = sibling_path(&exe, ".old");
        download_verified_pe(download_url, expected_size, &new_path)?;

        // Guard against an infinite update loop if a release asset accidentally matches the running binary.
        if let (Ok(cur_bytes), Ok(new_bytes)) = (fs::read(&exe), fs::read(&new_path)) {
            if cur_bytes == new_bytes {
                let _ = fs::remove_file(&new_path);
                return Err("Downloaded binary is identical to the running version".into());
            }
        }

        // Atomic Windows swap while running: rename active exe -> .old, then .new -> active exe.
        let _ = fs::remove_file(&old_path);
        if let Err(e) = fs::rename(&exe, &old_path) {
            let _ = fs::remove_file(&new_path);
            return Err(format!("Could not stage existing binary: {e}"));
        }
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
            let _ = fs::rename(&old_path, &exe);
            let _ = fs::remove_file(&new_path);
            return Err("Could not swap updated binary into place".into());
        }

        set_status(UpdateStatus::ReadyToRestart(tag_name.to_string()));
        Ok(())
    } else {
        // Read-only install directory (e.g., C:\Program Files\Beats): download the official
        // Inno Setup installer to %TEMP% so the user can apply it with UAC in one click.
        let asset = assets
            .iter()
            .find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| {
                        let low = n.to_ascii_lowercase();
                        low.contains("setup") && low.ends_with(".exe")
                    })
                    .unwrap_or(false)
            })
            .ok_or_else(|| "Setup installer asset not found in release".to_string())?;

        let asset_name = asset
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Beats-setup-x64.exe");
        let download_url = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing installer download URL".to_string())?;
        let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);

        set_status(UpdateStatus::Downloading(tag_name.to_string()));
        let installer_path = std::env::temp_dir().join(asset_name);
        download_verified_pe(download_url, expected_size, &installer_path)?;

        set_status(UpdateStatus::InstallerReady {
            version: tag_name.to_string(),
            path: installer_path,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer("v1.2.1", "1.2.0"));
        assert!(is_newer("v1.4.2", "1.4.1"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("v1.2.0", "1.2.0"));
        assert!(!is_newer("v1.1.9", "1.2.0"));
        assert!(!is_newer("invalid", "1.2.0"));
    }

    #[test]
    fn validates_github_asset_urls_strictly() {
        assert!(is_trusted_github_asset_url(
            "https://github.com/GreenDiary/Beats/releases/download/v1.4.2/Beats.exe"
        ));
        assert!(is_trusted_github_asset_url(
            "https://objects.githubusercontent.com/some/asset"
        ));
        assert!(!is_trusted_github_asset_url(
            "http://github.com/GreenDiary/Beats/releases/download/v1.4.2/Beats.exe"
        ));
        assert!(!is_trusted_github_asset_url(
            "https://evil.example.com/Beats.exe"
        ));
    }
}
