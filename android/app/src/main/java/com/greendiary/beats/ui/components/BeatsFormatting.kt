package com.greendiary.beats.ui.components

import uniffi.beats_android_ffi.FfiTrack
import java.util.Locale

fun formatDuration(sec: Double): String {
    val total = sec.toLong().coerceAtLeast(0L)
    val mins = total / 60L
    val rem = total % 60L
    return String.format(Locale.US, "%d:%02d", mins, rem)
}

fun trackSpecSummary(t: FfiTrack): String {
    val parts = mutableListOf<String>()
    if (t.codec.isNotBlank()) parts.add(t.codec.uppercase(Locale.US))
    if (t.sampleRateHz > 0u) {
        val khz = t.sampleRateHz.toDouble() / 1000.0
        val khzStr = if (khz % 1.0 == 0.0) "${khz.toInt()} kHz" else String.format(Locale.US, "%.1f kHz", khz)
        parts.add(khzStr)
    }
    if (t.bitDepth > 0u && t.lossless) {
        parts.add("${t.bitDepth}-bit")
    } else if (t.bitrateKbps > 0u) {
        parts.add("${t.bitrateKbps} kbps")
    }
    if (t.channels > 0u) {
        parts.add("${t.channels} ch")
    }
    return parts.joinToString(" · ").ifBlank { t.codec.ifBlank { "AUDIO" } }
}
