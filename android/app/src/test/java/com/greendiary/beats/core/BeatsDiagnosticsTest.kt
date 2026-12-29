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
    fun formatReportIncludesSummaryEventsAndCrash() {
        BeatsDiagnostics.recordError("Audio", "reopen failed", IllegalStateException("busy"))
        val report = BeatsDiagnostics.formatReport(
            appVersion = "1.0.4 (10004)",
            deviceSummary = "TestDevice (SDK 34)",
            summary = mapOf("OfflineLyrics" to "true"),
            recentEvents = BeatsDiagnostics.snapshotEvents(),
            lastCrash = "NullPointerException at Test:1",
        )
        assertTrue(report.contains("1.0.4 (10004)"))
        assertTrue(report.contains("OfflineLyrics: true"))
        assertTrue(report.contains("[ERROR] Audio: reopen failed (IllegalStateException: busy)"))
        assertTrue(report.contains("NullPointerException at Test:1"))
    }
}
