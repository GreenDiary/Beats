package com.greendiary.beats.core

enum class FocusRequestOutcome {
    GRANTED,
    DELAYED,
    FAILED,
}

enum class FocusEvent {
    GAIN,
    LOSS,
    LOSS_TRANSIENT,
    LOSS_TRANSIENT_CAN_DUCK,
}

data class TransportAction(
    val executeCoreOp: Boolean = false,
    val pauseAfterOp: Boolean = false,
    val wakeLock: Boolean? = null,
    val abandonFocus: Boolean = false,
    val toast: String? = null,
)

data class FocusReaction(
    val ducking: Boolean? = null,
    val play: Boolean = false,
    val pause: Boolean = false,
    val wakeLock: Boolean? = null,
)

data class RouteDisconnectAction(
    val pause: Boolean = false,
    val reopenOutput: Boolean = false,
    val wakeLock: Boolean? = null,
)

/**
 * Deterministic, pure-Kotlin state machine governing playback transport commands and
 * Android AudioFocus transitions (paused, playing, delayed during calls, or denied).
 */
class AudioFocusStateMachine {
    @Volatile
    var resumeAfterFocusLoss: Boolean = false
        private set

    fun onPlay(outcome: FocusRequestOutcome): TransportAction = when (outcome) {
        FocusRequestOutcome.GRANTED -> {
            resumeAfterFocusLoss = false
            TransportAction(executeCoreOp = true, wakeLock = true)
        }
        FocusRequestOutcome.DELAYED -> {
            resumeAfterFocusLoss = true
            TransportAction(toast = "Playback will resume after call ends")
        }
        FocusRequestOutcome.FAILED -> {
            resumeAfterFocusLoss = false
            TransportAction(toast = "Audio focus unavailable")
        }
    }

    fun onPause(): TransportAction {
        resumeAfterFocusLoss = false
        return TransportAction(
            executeCoreOp = true,
            wakeLock = false,
            abandonFocus = true,
        )
    }

    /**
     * Skipping tracks while paused switches the track cleanly without requesting audio focus
     * or auto-starting playback. Skipping while playing preserves focus and call-delay rules.
     */
    fun onSkipTrack(wasPlaying: Boolean, requestFocus: () -> FocusRequestOutcome): TransportAction {
        if (!wasPlaying) {
            return TransportAction(
                executeCoreOp = true,
                pauseAfterOp = true,
                wakeLock = false,
            )
        }
        return when (requestFocus()) {
            FocusRequestOutcome.GRANTED -> {
                resumeAfterFocusLoss = false
                TransportAction(executeCoreOp = true, wakeLock = true)
            }
            FocusRequestOutcome.DELAYED -> {
                resumeAfterFocusLoss = true
                TransportAction(
                    executeCoreOp = true,
                    pauseAfterOp = true,
                    wakeLock = false,
                    toast = "Switched track — paused during call",
                )
            }
            FocusRequestOutcome.FAILED -> {
                resumeAfterFocusLoss = false
                TransportAction(
                    executeCoreOp = true,
                    pauseAfterOp = true,
                    wakeLock = false,
                )
            }
        }
    }

    fun onPlayTrackList(outcome: FocusRequestOutcome): TransportAction = when (outcome) {
        FocusRequestOutcome.GRANTED -> {
            resumeAfterFocusLoss = false
            TransportAction(executeCoreOp = true, wakeLock = true)
        }
        FocusRequestOutcome.DELAYED -> {
            resumeAfterFocusLoss = true
            TransportAction(
                executeCoreOp = true,
                pauseAfterOp = true,
                wakeLock = false,
                toast = "Queued — playback will start after call ends",
            )
        }
        FocusRequestOutcome.FAILED -> {
            resumeAfterFocusLoss = false
            TransportAction(toast = "Audio focus unavailable")
        }
    }

    private var lastDisconnectMs: Long = Long.MIN_VALUE

    fun onBecomingNoisy(): TransportAction {
        resumeAfterFocusLoss = false
        return TransportAction(executeCoreOp = true, wakeLock = false)
    }

    /**
     * Idempotent output-disconnect handler shared by `ACTION_AUDIO_BECOMING_NOISY` and
     * `AudioDeviceCallback.onAudioDevicesRemoved`. Deduplicates simultaneous signals
     * arriving within `dedupWindowMs` (default 350 ms) so playback pauses and Oboe
     * reopens the output stream exactly once.
     */
    @Synchronized
    fun onOutputDisconnected(
        nowMs: Long,
        dedupWindowMs: Long = 350L,
    ): RouteDisconnectAction {
        val elapsed = if (lastDisconnectMs == Long.MIN_VALUE) Long.MAX_VALUE else nowMs - lastDisconnectMs
        if (elapsed in 0 until dedupWindowMs) {
            return RouteDisconnectAction()
        }
        lastDisconnectMs = nowMs
        resumeAfterFocusLoss = false
        return RouteDisconnectAction(
            pause = true,
            reopenOutput = true,
            wakeLock = false,
        )
    }

    fun onFocusChange(event: FocusEvent, isCurrentlyPlaying: Boolean): FocusReaction = when (event) {
        FocusEvent.LOSS -> {
            resumeAfterFocusLoss = false
            FocusReaction(ducking = false, pause = true, wakeLock = false)
        }
        FocusEvent.LOSS_TRANSIENT -> {
            resumeAfterFocusLoss = isCurrentlyPlaying
            FocusReaction(ducking = false, pause = true, wakeLock = false)
        }
        FocusEvent.LOSS_TRANSIENT_CAN_DUCK -> {
            FocusReaction(ducking = true)
        }
        FocusEvent.GAIN -> {
            val shouldResume = resumeAfterFocusLoss
            resumeAfterFocusLoss = false
            if (shouldResume) {
                FocusReaction(ducking = false, play = true, wakeLock = true)
            } else {
                FocusReaction(ducking = false)
            }
        }
    }
}
