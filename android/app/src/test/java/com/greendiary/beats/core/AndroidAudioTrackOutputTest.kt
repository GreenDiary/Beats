package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidAudioTrackOutputTest {

    @Test
    fun bufferSizeIsFrameAlignedAndAtLeast120Ms() {
        val buf48 = AndroidAudioTrackOutput.computeBufferSizeBytes(48_000, 7680)
        assertEquals(0, buf48 % 4)
        assertTrue("expected >= 120ms buffer at 48kHz", buf48 >= 48_000 * 4 * 120 / 1000)

        val buf44 = AndroidAudioTrackOutput.computeBufferSizeBytes(44_100, -2)
        assertEquals(0, buf44 % 4)
        assertTrue("expected >= 120ms buffer at 44.1kHz", buf44 >= 44_100 * 4 * 120 / 1000)
    }

    @Test
    fun sampleRateCandidatesPreferNativeRateWithFallback() {
        assertEquals(listOf(44_100, 48_000), AndroidAudioTrackOutput.selectSampleRateCandidates(44_100))
        assertEquals(listOf(48_000, 44_100), AndroidAudioTrackOutput.selectSampleRateCandidates(48_000))
        assertEquals(listOf(48_000, 44_100), AndroidAudioTrackOutput.selectSampleRateCandidates(96_000))
    }
}
