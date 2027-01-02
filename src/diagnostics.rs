//! Local, zero-telemetry structured diagnostics ring buffer for Beats Windows.
//! Nothing is ever transmitted; events are only written to disk when the user
//! explicitly clicks "Export Diagnostics".

use serde::Serialize;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_EVENTS: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct DiagEvent {
    pub timestamp_utc: String,
    pub level: String,
    pub tag: String,
    pub message: String,
}

static EVENTS: OnceLock<Mutex<VecDeque<DiagEvent>>> = OnceLock::new();

fn events_lock() -> &'static Mutex<VecDeque<DiagEvent>> {
    EVENTS.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_EVENTS)))
}

/// Format current UTC wall-clock time as `YYYY-MM-DDTHH:MM:SSZ` without external date crates.
pub fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

fn format_unix_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC Gregorian calendar)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn truncate_utf8(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

pub fn record(level: &str, tag: &str, message: impl AsRef<str>) {
    let entry = DiagEvent {
        timestamp_utc: utc_now(),
        level: level.to_string(),
        tag: tag.to_string(),
        message: truncate_utf8(message.as_ref(), 512),
    };
    if let Ok(mut guard) = events_lock().lock() {
        if guard.len() >= MAX_EVENTS {
            guard.pop_front();
        }
        guard.push_back(entry);
    }
}

pub fn record_error(tag: &str, message: impl AsRef<str>) {
    record("ERROR", tag, message);
}

pub fn snapshot_events() -> Vec<DiagEvent> {
    match events_lock().lock() {
        Ok(guard) => guard.iter().cloned().collect(),
        Err(_) => Vec::new(),
    }
}

/// Replace the user's home directory prefix with `%USERPROFILE%` (or `~`) so exported
/// diagnostics reports do not leak local Windows usernames when shared.
pub fn scrub_user_path(path: &Path) -> String {
    let raw = path.display().to_string();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            let raw_lower = raw.to_ascii_lowercase();
            let prof_lower = profile.to_ascii_lowercase();
            if raw_lower.starts_with(&prof_lower) {
                return format!("%USERPROFILE%{}", &raw[profile.len()..]);
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() && raw.starts_with(&home) {
            return format!("~{}", &raw[home.len()..]);
        }
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_timestamps() {
        assert_eq!(format_unix_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_utc(1_704_067_200), "2024-01-01T00:00:00Z");
    }

    #[test]
    fn ring_buffer_caps_at_max_events() {
        for i in 0..(MAX_EVENTS + 40) {
            record("INFO", "Test", format!("ev-{i}"));
        }
        let snap = snapshot_events();
        assert_eq!(snap.len(), MAX_EVENTS);
        assert_eq!(snap.last().map(|e| e.message.as_str()), Some("ev-239"));
    }
}
