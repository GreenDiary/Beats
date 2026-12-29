package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SleepTimerControllerTest {
    @Test
    fun monotonicCountdownExpiresExactlyOnce() {
        var nowMs = 10_000L
        val timer = SleepTimerController { nowMs }

        timer.setMinutes(2)
        assertTrue(timer.isActiveTimer)
        assertEquals(120L, timer.remainingSec.value)

        nowMs += 30_000L
        assertFalse(timer.tick())
        assertEquals(90L, timer.remainingSec.value)

        // Simulate device Doze jump past deadline
        nowMs += 100_000L
        assertTrue(timer.tick())
        assertFalse(timer.isActiveTimer)
        assertNull(timer.remainingSec.value)

        // Subsequent ticks must not re-fire
        assertFalse(timer.tick())
    }

    @Test
    fun zeroMinutesOrCancelClearsActiveTimer() {
        var nowMs = 5_000L
        val timer = SleepTimerController { nowMs }
        timer.setMinutes(15)
        assertEquals(900L, timer.remainingSec.value)

        timer.setMinutes(0)
        assertFalse(timer.isActiveTimer)
        assertNull(timer.remainingSec.value)

        timer.setMinutes(5)
        timer.cancel()
        assertFalse(timer.isActiveTimer)
        assertFalse(timer.tick())
    }
}
