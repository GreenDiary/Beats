//! Formatting and offline error classification helpers.

pub fn fmt_time(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// User-facing offline toast/status message.
pub const OFFLINE_MSG: &str = "Uh oh, you are offline";

/// Detect network/DNS/connection errors so raw backend URLs and tracebacks are never shown when offline.
pub fn is_offline_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    [
        "uh oh, you are offline",
        "getaddrinfo failed",
        "failed to resolve",
        "error sending request",
        "transporterror",
        "name or service not known",
        "no such host",
        "temporary failure in name resolution",
        "network is unreachable",
        "errno 11001",
        "dns error",
        "unable to download webpage",
        "connection refused",
        "connection reset",
        "nodename nor servname",
        "failed to lookup address",
        "no internet",
        "stream connection lost",
        "i/o error",
        "input/output error",
        "error number -10054",
        "error number -10060",
        "error number -10051",
        "error number -10065",
        "error number -138",
        "error number -5",
        "timed out",
        "host is unreachable",
        "network is down",
        "tls fatal alert",
        "could not resolve",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}
