package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class BeatsDiagnosticsTest {
    @Before
    fun setUp() {
        BeatsDiagnostics.clearForTests()
    }

    @Test
    fun ringBufferEvictsOldestBeyondCapacity() {
        for (i in 1..250) {
            BeatsDiagnostics.record("INFO", "Test", "event-$i")
        }
        val snap = BeatsDiagnostics.snapshotEvents()
        assertEquals(200, snap.size)
        assertEquals("event-51", snap.first().message)
        assertEquals("event-250", snap.last().message)
    }

    @Test
    fun formatReportIncludesSummaryEventsAndCrashAsJson() {
        BeatsDiagnostics.recordError("Audio", "reopen failed", IllegalStateException("busy"))
        val report = BeatsDiagnostics.formatReport(
            appVersion = "1.0.11 (10011)",
            deviceSummary = "TestDevice (SDK 34)",
            summary = mapOf("offline_lyrics_only" to "true"),
            recentEvents = BeatsDiagnostics.snapshotEvents(),
            lastCrash = "NullPointerException at Test:1\nline2 \"quoted\"",
        )
        assertTrue(report.startsWith("{"))
        assertTrue(report.endsWith("}"))
        assertTrue(report.contains("\"schema_version\": 2"))
        assertTrue(report.contains("\"version\": \"1.0.11 (10011)\""))
        assertTrue(report.contains("\"offline_lyrics_only\": \"true\""))
        assertTrue(report.contains("\"level\": \"ERROR\""))
        assertTrue(report.contains("\"tag\": \"Audio\""))
        assertTrue(report.contains("\"message\": \"reopen failed (IllegalStateException: busy)\""))
        assertTrue(report.contains("\"last_crash\": \"NullPointerException at Test:1\\nline2 \\\"quoted\\\"\""))
    }
}
