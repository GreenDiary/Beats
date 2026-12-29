package com.greendiary.beats.core

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Single authoritative sleep-timer countdown backed by a monotonic clock that includes deep
 * sleep (Android `SystemClock.elapsedRealtime()`), immune to wall-clock / timezone jumps.
 */
class SleepTimerController(
    private val elapsedRealtimeMs: () -> Long,
) {
    @Volatile
    private var deadlineElapsedMs: Long? = null

    private val _remainingSec = MutableStateFlow<Long?>(null)
    val remainingSec: StateFlow<Long?> = _remainingSec.asStateFlow()

    val isActiveTimer: Boolean
        get() = deadlineElapsedMs != null

    fun setMinutes(minutes: Int) {
        val secs = minutes.toLong() * 60L
        if (secs > 0L) {
            deadlineElapsedMs = elapsedRealtimeMs() + secs * 1000L
            _remainingSec.value = secs
        } else {
            cancel()
        }
    }

    fun cancel() {
        deadlineElapsedMs = null
        _remainingSec.value = null
    }

    /**
     * Advances the countdown against the monotonic clock.
     * Returns `true` exactly once when the timer expires.
     */
    fun tick(): Boolean {
        val dl = deadlineElapsedMs ?: return false
        val remMs = dl - elapsedRealtimeMs()
        if (remMs <= 0L) {
            deadlineElapsedMs = null
            _remainingSec.value = null
            return true
        }
        _remainingSec.value = (remMs + 999L) / 1000L
        return false
    }
}
