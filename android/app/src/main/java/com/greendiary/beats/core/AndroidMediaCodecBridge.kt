package com.greendiary.beats.core

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import uniffi.beats_android_ffi.AndroidMediaDecoderBridge
import uniffi.beats_android_ffi.FfiMediaOpenResult
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.abs
import kotlin.math.sign
import kotlin.math.tanh

/**
 * Zero-bloat Android OS fallback decoder powered by [MediaExtractor] + [MediaCodec].
 *
 * Rust's Symphonia + Opus-Pure pipeline handles FLAC, ALAC, WAV, AIFF, MP3, AAC-LC, Vorbis,
 * and Ogg/MP4 Opus natively at full float precision. Whenever a file uses an OS/OEM codec or
 * container Symphonia does not support (HE-AAC / xHE-AAC, AMR-NB/WB, AC-3/E-AC-3, WMA, 3GP,
 * MKA/WebM variants, or quirky muxes), the Rust engine falls back to this bridge so every
 * format playable by Android plays seamlessly through Beats' DSP and Oboe/AAudio output.
 */
class AndroidMediaCodecBridge : AndroidMediaDecoderBridge {

    private class Session(
        val extractor: MediaExtractor,
        val codec: MediaCodec,
        @Volatile var sampleRate: Int,
        @Volatile var channels: Int,
        @Volatile var pcmEncoding: Int,
    ) {
        val lock = Any()
        var inputEof = false
        var outputEof = false
        // Interleaved stereo f32 FIFO: [L0, R0, L1, R1, ...]
        var fifo = FloatArray(16_384)
        var fifoHead = 0
        var fifoTail = 0

        fun availableFrames(): Int = (fifoTail - fifoHead) / 2

        fun clearFifo() {
            fifoHead = 0
            fifoTail = 0
        }

        fun appendStereoFrame(l: Float, r: Float) {
            if (fifoTail + 2 > fifo.size) {
                val len = fifoTail - fifoHead
                if (fifoHead > 0 && len + 2 <= fifo.size) {
                    System.arraycopy(fifo, fifoHead, fifo, 0, len)
                    fifoHead = 0
                    fifoTail = len
                } else {
                    val grown = FloatArray(maxOf(fifo.size * 2, len + 4096))
                    System.arraycopy(fifo, fifoHead, grown, 0, len)
                    fifo = grown
                    fifoHead = 0
                    fifoTail = len
                }
            }
            fifo[fifoTail++] = l
            fifo[fifoTail++] = r
        }

        fun drainBytes(maxFrames: Int): ByteArray {
            val take = minOf(maxFrames, availableFrames())
            if (take <= 0) return ByteArray(0)
            val out = ByteBuffer.allocate(take * 8).order(ByteOrder.LITTLE_ENDIAN)
            for (i in 0 until take) {
                out.putFloat(fifo[fifoHead++])
                out.putFloat(fifo[fifoHead++])
            }
            if (fifoHead == fifoTail) {
                fifoHead = 0
                fifoTail = 0
            }
            return out.array()
        }
    }

    private val nextHandle = AtomicLong(1L)
    private val sessions = ConcurrentHashMap<Long, Session>()

    override fun openTrack(path: String, startSec: Double): FfiMediaOpenResult {
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        return try {
            extractor.setDataSource(path)
            var audioTrackIndex = -1
            var trackFormat: MediaFormat? = null
            var mime = ""
            for (i in 0 until extractor.trackCount) {
                val fmt = extractor.getTrackFormat(i)
                val m = fmt.getString(MediaFormat.KEY_MIME).orEmpty()
                if (m.startsWith("audio/")) {
                    audioTrackIndex = i
                    trackFormat = fmt
                    mime = m
                    break
                }
            }
            if (audioTrackIndex < 0 || trackFormat == null) {
                extractor.release()
                return FfiMediaOpenResult(
                    handle = 0L,
                    sampleRate = 0u,
                    channels = 0u,
                    durationSec = 0.0,
                    codec = "",
                    error = "No audio track found by Android MediaExtractor",
                )
            }

            extractor.selectTrack(audioTrackIndex)
            if (startSec > 0.05) {
                extractor.seekTo(
                    (startSec * 1_000_000.0).toLong(),
                    MediaExtractor.SEEK_TO_CLOSEST_SYNC,
                )
            }

            val sampleRate = if (trackFormat.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                trackFormat.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8_000)
            } else {
                48_000
            }
            val channels = if (trackFormat.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                trackFormat.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceIn(1, 16)
            } else {
                2
            }
            val durationSec = if (trackFormat.containsKey(MediaFormat.KEY_DURATION)) {
                trackFormat.getLong(MediaFormat.KEY_DURATION).toDouble() / 1_000_000.0
            } else {
                0.0
            }
            val pcmEncoding = if (trackFormat.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                trackFormat.getInteger(MediaFormat.KEY_PCM_ENCODING)
            } else {
                AudioFormat.ENCODING_PCM_16BIT
            }

            val mc = MediaCodec.createDecoderByType(mime)
            codec = mc
            mc.configure(trackFormat, null, null, 0)
            mc.start()

            val handle = nextHandle.getAndIncrement()
            sessions[handle] = Session(
                extractor = extractor,
                codec = mc,
                sampleRate = sampleRate,
                channels = channels,
                pcmEncoding = pcmEncoding,
            )
            FfiMediaOpenResult(
                handle = handle,
                sampleRate = sampleRate.toUInt(),
                channels = channels.toUShort(),
                durationSec = durationSec.coerceAtLeast(0.0),
                codec = mimeToShortCodec(mime),
                error = null,
            )
        } catch (t: Throwable) {
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            runCatching { extractor.release() }
            val msg = t.message?.takeIf { it.isNotBlank() } ?: t::class.java.simpleName
            BeatsDiagnostics.record("WARN", "MediaCodec", "Fallback open failed for ${File(path).name}: $msg")
            FfiMediaOpenResult(
                handle = 0L,
                sampleRate = 0u,
                channels = 0u,
                durationSec = 0.0,
                codec = "",
                error = msg,
            )
        }
    }

    override fun readPcm(handle: Long, maxFrames: UInt): ByteArray {
        val session = sessions[handle] ?: return ByteArray(0)
        val want = maxFrames.toInt().coerceIn(1, 16_384)
        synchronized(session.lock) {
            val info = MediaCodec.BufferInfo()
            var emptyPolls = 0
            while (session.availableFrames() < want && !session.outputEof && emptyPolls < 40) {
                try {
                    if (!session.inputEof) {
                        val inIdx = session.codec.dequeueInputBuffer(4_000L)
                        if (inIdx >= 0) {
                            val inBuf = session.codec.getInputBuffer(inIdx)
                            if (inBuf != null) {
                                inBuf.clear()
                                val sampleSize = session.extractor.readSampleData(inBuf, 0)
                                if (sampleSize < 0) {
                                    session.codec.queueInputBuffer(
                                        inIdx,
                                        0,
                                        0,
                                        0L,
                                        MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                                    )
                                    session.inputEof = true
                                } else {
                                    val pts = session.extractor.sampleTime.coerceAtLeast(0L)
                                    session.codec.queueInputBuffer(inIdx, 0, sampleSize, pts, 0)
                                    session.extractor.advance()
                                }
                            }
                        }
                    }

                    val outIdx = session.codec.dequeueOutputBuffer(info, 8_000L)
                    when {
                        outIdx >= 0 -> {
                            emptyPolls = 0
                            val outBuf = session.codec.getOutputBuffer(outIdx)
                            if (outBuf != null && info.size > 0) {
                                outBuf.position(info.offset)
                                outBuf.limit(info.offset + info.size)
                                decodePcmIntoFifo(session, outBuf, info.size)
                            }
                            session.codec.releaseOutputBuffer(outIdx, false)
                            if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                                session.outputEof = true
                            }
                        }

                        outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            emptyPolls = 0
                            val outFmt = session.codec.outputFormat
                            if (outFmt.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                                session.sampleRate =
                                    outFmt.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8_000)
                            }
                            if (outFmt.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                                session.channels =
                                    outFmt.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceIn(1, 16)
                            }
                            if (outFmt.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                                session.pcmEncoding = outFmt.getInteger(MediaFormat.KEY_PCM_ENCODING)
                            }
                        }

                        outIdx == MediaCodec.INFO_TRY_AGAIN_LATER -> {
                            emptyPolls++
                        }
                    }
                } catch (t: Throwable) {
                    BeatsDiagnostics.record(
                        "ERROR",
                        "MediaCodec",
                        "Decode error: ${t.message ?: t::class.java.simpleName}",
                    )
                    session.outputEof = true
                    break
                }
            }
            return session.drainBytes(want)
        }
    }

    override fun currentSampleRate(handle: Long): UInt {
        return (sessions[handle]?.sampleRate ?: 0).coerceAtLeast(0).toUInt()
    }

    override fun seekTo(handle: Long, seconds: Double): Boolean {
        val session = sessions[handle] ?: return false
        synchronized(session.lock) {
            return try {
                session.clearFifo()
                session.extractor.seekTo(
                    (seconds.coerceAtLeast(0.0) * 1_000_000.0).toLong(),
                    MediaExtractor.SEEK_TO_CLOSEST_SYNC,
                )
                session.codec.flush()
                session.inputEof = false
                session.outputEof = false
                true
            } catch (t: Throwable) {
                BeatsDiagnostics.record(
                    "ERROR",
                    "MediaCodec",
                    "Seek error: ${t.message ?: t::class.java.simpleName}",
                )
                false
            }
        }
    }

    override fun closeTrack(handle: Long) {
        val session = sessions.remove(handle) ?: return
        synchronized(session.lock) {
            runCatching { session.codec.stop() }
            runCatching { session.codec.release() }
            runCatching { session.extractor.release() }
        }
    }

    private fun decodePcmIntoFifo(session: Session, buf: ByteBuffer, byteCount: Int) {
        val le = buf.slice().order(ByteOrder.LITTLE_ENDIAN)
        val ch = session.channels.coerceIn(1, 16)
        val encoding = session.pcmEncoding
        val bytesPerSample = when (encoding) {
            AudioFormat.ENCODING_PCM_FLOAT, AudioFormat.ENCODING_PCM_32BIT -> 4
            AudioFormat.ENCODING_PCM_24BIT_PACKED -> 3
            AudioFormat.ENCODING_PCM_8BIT -> 1
            else -> 2
        }
        val frameBytes = bytesPerSample * ch
        if (frameBytes <= 0) return
        val frameCount = byteCount / frameBytes
        if (frameCount <= 0) return

        val sampleTmp = FloatArray(ch)
        val stereoOut = FloatArray(2)
        for (f in 0 until frameCount) {
            for (c in 0 until ch) {
                sampleTmp[c] = when (encoding) {
                    AudioFormat.ENCODING_PCM_FLOAT -> {
                        val v = le.float
                        if (v.isFinite()) v else 0f
                    }
                    AudioFormat.ENCODING_PCM_32BIT -> le.int / 2_147_483_648f
                    AudioFormat.ENCODING_PCM_24BIT_PACKED -> {
                        val b0 = le.get().toInt() and 0xFF
                        val b1 = le.get().toInt() and 0xFF
                        val b2 = le.get().toInt() // sign-extended top byte
                        val s24 = (b2 shl 16) or (b1 shl 8) or b0
                        s24 / 8_388_608f
                    }
                    AudioFormat.ENCODING_PCM_8BIT -> ((le.get().toInt() and 0xFF) - 128) / 128f
                    else -> le.short / 32_768f
                }
            }
            downmixSmpteToStereo(sampleTmp, ch, stereoOut)
            session.appendStereoFrame(stereoOut[0], stereoOut[1])
        }
    }

    companion object {
        private const val SQRT_HALF = 0.70710678f

        internal fun softLimit(s: Float): Float {
            if (!s.isFinite()) return 0f
            val a = abs(s)
            val knee = 0.94f
            val headroom = 0.055f
            return if (a <= knee) {
                s
            } else {
                sign(s) * (knee + headroom * tanh(((a - knee) / headroom).toDouble()).toFloat())
            }
        }

        /**
         * ITU-R BS.775 stereo downmix for Android MediaCodec SMPTE/WAV channel layouts (1..8 ch):
         *   1ch: [M]
         *   2ch: [FL, FR]
         *   3ch: [FL, FR, FC]
         *   4ch: [FL, FR, BL, BR]
         *   5ch: [FL, FR, FC, BL, BR]
         *   6ch (5.1): [FL, FR, FC, LFE, BL, BR]  (LFE excluded per BS.775)
         *   7ch (6.1): [FL, FR, FC, LFE, BC, SL, SR]
         *   8ch (7.1): [FL, FR, FC, LFE, BL, BR, SL, SR]
         */
        internal fun downmixSmpteToStereo(frame: FloatArray, ch: Int, out: FloatArray) {
            when (ch) {
                0 -> {
                    out[0] = 0f
                    out[1] = 0f
                }
                1 -> {
                    val m = if (frame[0].isFinite()) frame[0].coerceIn(-4f, 4f) else 0f
                    out[0] = m
                    out[1] = m
                }
                2 -> {
                    out[0] = if (frame[0].isFinite()) frame[0].coerceIn(-4f, 4f) else 0f
                    out[1] = if (frame[1].isFinite()) frame[1].coerceIn(-4f, 4f) else 0f
                }
                3 -> {
                    val c = frame[2] * SQRT_HALF
                    out[0] = softLimit(frame[0] + c)
                    out[1] = softLimit(frame[1] + c)
                }
                4 -> {
                    out[0] = softLimit(frame[0] + frame[2] * SQRT_HALF)
                    out[1] = softLimit(frame[1] + frame[3] * SQRT_HALF)
                }
                5 -> {
                    val c = frame[2] * SQRT_HALF
                    out[0] = softLimit(frame[0] + c + frame[3] * SQRT_HALF)
                    out[1] = softLimit(frame[1] + c + frame[4] * SQRT_HALF)
                }
                6 -> {
                    val c = frame[2] * SQRT_HALF
                    out[0] = softLimit(frame[0] + c + frame[4] * SQRT_HALF)
                    out[1] = softLimit(frame[1] + c + frame[5] * SQRT_HALF)
                }
                7 -> {
                    val c = frame[2] * SQRT_HALF
                    val bc = frame[4] * 0.5f
                    out[0] = softLimit(frame[0] + c + bc + frame[5] * SQRT_HALF)
                    out[1] = softLimit(frame[1] + c + bc + frame[6] * SQRT_HALF)
                }
                else -> {
                    val c = frame[2] * SQRT_HALF
                    out[0] = softLimit(frame[0] + c + (frame[4] + frame[6]) * 0.5f)
                    out[1] = softLimit(frame[1] + c + (frame[5] + frame[7]) * 0.5f)
                }
            }
        }
    }

    private fun mimeToShortCodec(mime: String): String = when (mime.lowercase()) {
        "audio/mp4a-latm" -> "AAC"
        "audio/mpeg" -> "MP3"
        "audio/opus" -> "OPUS"
        "audio/vorbis" -> "OGG"
        "audio/flac" -> "FLAC"
        "audio/raw" -> "PCM"
        "audio/3gpp" -> "AMR"
        "audio/amr-wb" -> "AMR-WB"
        "audio/ac3" -> "AC3"
        "audio/eac3" -> "E-AC3"
        "audio/x-ms-wma" -> "WMA"
        else -> mime.substringAfter("audio/").uppercase().take(8).ifEmpty { "AUDIO" }
    }
}
