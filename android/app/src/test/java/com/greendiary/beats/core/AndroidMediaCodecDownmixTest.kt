package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidMediaCodecDownmixTest {

    @Test
    fun quadLayoutMapsBackLeftAndBackRightSeparately() {
        val out = FloatArray(2)
        // 4ch SMPTE: [FL, FR, BL, BR]
        AndroidMediaCodecBridge.downmixSmpteToStereo(floatArrayOf(0.0f, 0.0f, 0.5f, 0.0f), 4, out)
        assertEquals(0.5f * 0.70710678f, out[0], 1e-4f)
        assertEquals(0.0f, out[1], 1e-5f)

        AndroidMediaCodecBridge.downmixSmpteToStereo(floatArrayOf(0.0f, 0.0f, 0.0f, 0.5f), 4, out)
        assertEquals(0.0f, out[0], 1e-5f)
        assertEquals(0.5f * 0.70710678f, out[1], 1e-4f)
    }

    @Test
    fun fivePointOneExcludesLfeAndBalancesCenter() {
        val out = FloatArray(2)
        // 5.1 SMPTE: [FL, FR, FC, LFE, BL, BR]
        AndroidMediaCodecBridge.downmixSmpteToStereo(
            floatArrayOf(0.2f, 0.1f, 0.4f, 0.99f, 0.2f, 0.0f),
            6,
            out,
        )
        val expectedL = 0.2f + 0.4f * 0.70710678f + 0.2f * 0.70710678f
        val expectedR = 0.1f + 0.4f * 0.70710678f
        assertEquals(expectedL, out[0], 1e-4f)
        assertEquals(expectedR, out[1], 1e-4f)
    }

    @Test
    fun sevenPointOneUsesAllSurroundsAndSoftLimitsPeaks() {
        val out = FloatArray(2)
        // 7.1 SMPTE: [FL, FR, FC, LFE, BL, BR, SL, SR]
        AndroidMediaCodecBridge.downmixSmpteToStereo(
            floatArrayOf(0.9f, 0.9f, 0.9f, 0.9f, 0.9f, 0.9f, 0.9f, 0.9f),
            8,
            out,
        )
        assertTrue("left should soft-limit below 1.0, got ${out[0]}", out[0] in 0.94f..0.999f)
        assertTrue("right should soft-limit below 1.0, got ${out[1]}", out[1] in 0.94f..0.999f)
    }
}
