package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioFocusStateMachineTest {
    @Test
    fun playGrantedStartsAndAcquiresWakeLock() {
        val sm = AudioFocusStateMachine()
        val action = sm.onPlay(FocusRequestOutcome.GRANTED)
        assertTrue(action.executeCoreOp)
        assertEquals(true, action.wakeLock)
        assertFalse(sm.resumeAfterFocusLoss)
    }

    @Test
    fun playDelayedMarksResumeWithoutStartingImmediately() {
        val sm = AudioFocusStateMachine()
        val action = sm.onPlay(FocusRequestOutcome.DELAYED)
        assertFalse(action.executeCoreOp)
        assertTrue(sm.resumeAfterFocusLoss)
        assertNotNull(action.toast)
    }

    @Test
    fun skipWhilePausedRequestsFocusAndAutoPlays() {
        val sm = AudioFocusStateMachine()
        var focusRequested = false
        val action = sm.onSkipTrack(wasPlaying = false) {
            focusRequested = true
            FocusRequestOutcome.GRANTED
        }
        assertTrue("Explicit skip while paused should request audio focus to auto-play", focusRequested)
        assertTrue(action.executeCoreOp)
        assertFalse(action.pauseAfterOp)
        assertEquals(true, action.wakeLock)
        assertFalse(sm.resumeAfterFocusLoss)
    }

    @Test
    fun skipWhilePlayingRespectsDelayedCallFocus() {
        val sm = AudioFocusStateMachine()
        val action = sm.onSkipTrack(wasPlaying = true) { FocusRequestOutcome.DELAYED }
        assertTrue(action.executeCoreOp)
        assertTrue(action.pauseAfterOp)
        assertTrue(sm.resumeAfterFocusLoss)
    }

    @Test
    fun transientFocusLossResumesOnGainWhilePermanentLossDoesNot() {
        val sm = AudioFocusStateMachine()
        val lossTransient = sm.onFocusChange(FocusEvent.LOSS_TRANSIENT, isCurrentlyPlaying = true)
        assertTrue(lossTransient.pause)
        assertTrue(sm.resumeAfterFocusLoss)

        val gainAfterTransient = sm.onFocusChange(FocusEvent.GAIN, isCurrentlyPlaying = false)
        assertTrue(gainAfterTransient.play)
        assertEquals(true, gainAfterTransient.wakeLock)
        assertFalse(sm.resumeAfterFocusLoss)

        val permLoss = sm.onFocusChange(FocusEvent.LOSS, isCurrentlyPlaying = true)
        assertTrue(permLoss.pause)
        assertFalse(sm.resumeAfterFocusLoss)

        val gainAfterPerm = sm.onFocusChange(FocusEvent.GAIN, isCurrentlyPlaying = false)
        assertFalse(gainAfterPerm.play)
    }

    @Test
    fun canDuckEnablesDuckingWithoutPausing() {
        val sm = AudioFocusStateMachine()
        val duck = sm.onFocusChange(FocusEvent.LOSS_TRANSIENT_CAN_DUCK, isCurrentlyPlaying = true)
        assertEquals(true, duck.ducking)
        assertFalse(duck.pause)
    }

    @Test
    fun outputDisconnectedIsIdempotentWithinDedupWindow() {
        val sm = AudioFocusStateMachine()
        val first = sm.onOutputDisconnected(nowMs = 10_000L)
        assertTrue(first.pause)
        assertTrue(first.reopenOutput)
        assertEquals(false, first.wakeLock)

        // Second signal from AudioDeviceCallback 80 ms later is deduplicated
        val dup = sm.onOutputDisconnected(nowMs = 10_080L)
        assertFalse(dup.pause)
        assertFalse(dup.reopenOutput)

        // After the 350 ms window elapses, a subsequent disconnect is processed normally
        val later = sm.onOutputDisconnected(nowMs = 10_500L)
        assertTrue(later.pause)
        assertTrue(later.reopenOutput)
    }
}
