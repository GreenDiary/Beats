package com.greendiary.beats.core

import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.audiofx.AudioEffect
import android.os.Process
import uniffi.beats_android_ffi.AndroidAudioOutputBridge
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Native Android [AudioTrack] (`ENCODING_PCM_16BIT`, `USAGE_MEDIA`, `CONTENT_TYPE_MUSIC`,
 * `PERFORMANCE_MODE_NONE`) output bridge fed lock-free from Rust's `SpscAudioRing`.
 *
 * Unlike native Oboe/AAudio `PCM_FLOAT` streams—which bypass OEM deep-buffer audio processing
 * on Motorola (Dolby Atmos), Xiaomi, Realme, OnePlus, and Samsung devices—this output routes
 * through Android's standard music playback mixer and explicitly broadcasts
 * [AudioEffect.ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION] /
 * [AudioEffect.ACTION_CLOSE_AUDIO_EFFECT_CONTROL_SESSION], matching Musicolet's playback path
 * while preserving 100% of Beats' Rust decoder, 48-tap sinc resampler, gapless engine, and EQ.
 */
class AndroidAudioTrackOutput(
    private val context: Context,
    private val pullPcm: (UInt) -> ByteArray,
) : AndroidAudioOutputBridge {

    private val stateLock = Any()
    private val running = AtomicBoolean(false)
    private val healthy = AtomicBoolean(false)

    @Volatile
    private var activeTrack: AudioTrack? = null

    @Volatile
    private var writerThread: Thread? = null

    @Volatile
    private var activeSessionId: Int = AudioManager.ERROR

    override fun openOutput(preferredSampleRate: UInt): UInt {
        closeOutput()

        val candidates = selectSampleRateCandidates(preferredSampleRate.toInt())
        var createdTrack: AudioTrack? = null
        var chosenSr = 0

        for (sr in candidates) {
            val attempt = runCatching { buildAudioTrack(sr) }.getOrNull()
            if (attempt != null && attempt.state == AudioTrack.STATE_INITIALIZED) {
                createdTrack = attempt
                chosenSr = attempt.sampleRate.takeIf { it >= 8_000 } ?: sr
                break
            } else {
                runCatching { attempt?.release() }
            }
        }

        val track = createdTrack ?: return 0u
        val sessionId = track.audioSessionId

        try {
            track.play()
        } catch (t: Throwable) {
            BeatsDiagnostics.record("ERROR", "AudioTrack", "play() failed: ${t.message}")
            runCatching { track.release() }
            return 0u
        }

        broadcastEffectSession(AudioEffect.ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION, sessionId)

        running.set(true)
        healthy.set(true)

        val thread = Thread(
            {
                runCatching {
                    Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
                }
                while (running.get()) {
                    val pcm = try {
                        pullPcm(CHUNK_FRAMES)
                    } catch (t: Throwable) {
                        BeatsDiagnostics.record("ERROR", "AudioTrack", "pullPcm failed: ${t.message}")
                        healthy.set(false)
                        break
                    }
                    if (!running.get()) break
                    if (pcm.isEmpty()) continue

                    val written = try {
                        track.write(pcm, 0, pcm.size, AudioTrack.WRITE_BLOCKING)
                    } catch (t: Throwable) {
                        if (running.get()) {
                            BeatsDiagnostics.record("ERROR", "AudioTrack", "write threw: ${t.message}")
                            healthy.set(false)
                        }
                        break
                    }
                    if (written < 0) {
                        if (running.get()) {
                            BeatsDiagnostics.record("WARN", "AudioTrack", "write error code=$written")
                            healthy.set(false)
                        }
                        break
                    } else if (written == 0 && running.get()) {
                        runCatching { Thread.sleep(2L) }
                    }
                }
            },
            "beats-audiotrack-out",
        ).apply {
            isDaemon = true
        }

        synchronized(stateLock) {
            activeTrack = track
            writerThread = thread
            activeSessionId = sessionId
        }
        thread.start()

        BeatsDiagnostics.record(
            "INFO",
            "AudioTrack",
            "Opened PCM_16BIT output sr=${chosenSr}Hz sessionId=$sessionId",
        )
        return chosenSr.toUInt()
    }

    override fun closeOutput() {
        val track: AudioTrack?
        val thread: Thread?
        val sessionId: Int

        synchronized(stateLock) {
            running.set(false)
            healthy.set(false)
            track = activeTrack
            activeTrack = null
            thread = writerThread
            writerThread = null
            sessionId = activeSessionId
            activeSessionId = AudioManager.ERROR
        }

        if (track != null) {
            runCatching { track.pause() }
            runCatching { track.flush() }
            runCatching { track.stop() }
        }
        if (thread != null && thread !== Thread.currentThread()) {
            runCatching { thread.join(300L) }
        }
        if (sessionId != AudioManager.ERROR && sessionId > 0) {
            broadcastEffectSession(AudioEffect.ACTION_CLOSE_AUDIO_EFFECT_CONTROL_SESSION, sessionId)
        }
        if (track != null) {
            runCatching { track.release() }
        }
    }

    override fun isOutputHealthy(): Boolean {
        if (!running.get() || !healthy.get()) return false
        val track = activeTrack ?: return false
        return track.state == AudioTrack.STATE_INITIALIZED &&
            track.playState == AudioTrack.PLAYSTATE_PLAYING
    }

    private fun buildAudioTrack(sampleRate: Int): AudioTrack {
        val minBuf = AudioTrack.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        val bufBytes = computeBufferSizeBytes(sampleRate, minBuf)
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(sampleRate)
            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
            .build()
        return AudioTrack.Builder()
            .setAudioAttributes(attrs)
            .setAudioFormat(format)
            .setBufferSizeInBytes(bufBytes)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_NONE)
            .build()
    }

    private fun broadcastEffectSession(action: String, sessionId: Int) {
        if (sessionId == AudioManager.ERROR || sessionId <= 0) return
        runCatching {
            val intent = Intent(action).apply {
                putExtra(AudioEffect.EXTRA_AUDIO_SESSION, sessionId)
                putExtra(AudioEffect.EXTRA_PACKAGE_NAME, context.packageName)
                putExtra(AudioEffect.EXTRA_CONTENT_TYPE, AudioEffect.CONTENT_TYPE_MUSIC)
            }
            context.sendBroadcast(intent)
        }
    }

    companion object {
        private const val CHUNK_FRAMES: UInt = 1024u
        private const val FRAME_BYTES: Int = 4 // Stereo 16-bit PCM = 2 channels * 2 bytes
        private const val TARGET_BUFFER_MS: Int = 120

        internal fun selectSampleRateCandidates(preferredSampleRate: Int): List<Int> {
            return if (preferredSampleRate == 44_100) {
                listOf(44_100, 48_000)
            } else {
                listOf(48_000, 44_100)
            }
        }

        internal fun computeBufferSizeBytes(sampleRate: Int, minBufBytes: Int): Int {
            val safeSr = sampleRate.coerceIn(8_000, 192_000)
            val safeMin = if (minBufBytes > 0) minBufBytes * 2 else safeSr * FRAME_BYTES / 10
            val targetBytes = (safeSr.toLong() * FRAME_BYTES * TARGET_BUFFER_MS / 1000L).toInt()
            val raw = maxOf(safeMin, targetBytes, 4096)
            // Align upward to a 4-byte stereo 16-bit PCM frame boundary
            val rem = raw % FRAME_BYTES
            return if (rem == 0) raw else raw + (FRAME_BYTES - rem)
        }
    }
}
