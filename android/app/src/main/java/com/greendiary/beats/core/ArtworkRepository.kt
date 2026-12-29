package com.greendiary.beats.core

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.ui.graphics.Color
import androidx.palette.graphics.Palette
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/**
 * OOM-safe cover-art LRU cache, Binder-safe notification JPEG compressor,
 * and Palette-based ambient color extractor.
 */
class ArtworkRepository(
    private val scope: CoroutineScope,
    private val getCoverArtBytes: (Long) -> ByteArray?,
    private val getTrackPath: (Long) -> String?,
    private val onArtUpdated: () -> Unit,
) {
    private val artCache = object : LruCache<Long, Bitmap>(24 * 1024) {
        override fun sizeOf(key: Long, value: Bitmap): Int =
            (value.byteCount / 1024).coerceAtLeast(1)
    }
    private val notifArtCache = object : LruCache<Long, ByteArray>(4 * 1024) {
        override fun sizeOf(key: Long, value: ByteArray): Int =
            (value.size / 1024).coerceAtLeast(1)
    }
    private val missingArt = HashSet<Long>()
    private val notifArtInFlight = HashSet<Long>()

    fun clearMissingCache() {
        synchronized(missingArt) { missingArt.clear() }
    }

    private fun resolveRawArtBytesSync(context: Context, trackId: Long): ByteArray? {
        val embeddedOrFs = runCatching { getCoverArtBytes(trackId) }.getOrNull()
        if (embeddedOrFs != null && embeddedOrFs.isNotEmpty()) return embeddedOrFs
        val path = runCatching { getTrackPath(trackId) }.getOrNull() ?: return null
        if (path.isBlank()) return null
        return SafSidecarBridge.findSidecarArtBytes(context, path)
    }

    private fun decodeDownsampledBitmap(bytes: ByteArray, maxDim: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val w = bounds.outWidth
        val h = bounds.outHeight
        if (w <= 0 || h <= 0) return null
        var sampleSize = 1
        while (w / sampleSize > maxDim * 2 || h / sampleSize > maxDim * 2) {
            sampleSize *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sampleSize
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) }.getOrNull()
    }

    private fun buildBinderSafeNotificationArt(trackId: Long, rawBytes: ByteArray): ByteArray? {
        if (rawBytes.size <= 256 * 1024) {
            notifArtCache.put(trackId, rawBytes)
            return rawBytes
        }
        val bmp = decodeDownsampledBitmap(rawBytes, 512) ?: return null
        val compressed = try {
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.JPEG, 85, out)
            out.toByteArray()
        } finally {
            bmp.recycle()
        }
        if (compressed.isNotEmpty()) {
            notifArtCache.put(trackId, compressed)
            return compressed
        }
        return null
    }

    suspend fun loadCoverBitmap(context: Context, trackId: Long): Bitmap? = withContext(Dispatchers.IO) {
        artCache.get(trackId)?.let { return@withContext it }
        if (synchronized(missingArt) { missingArt.contains(trackId) }) return@withContext null
        val bytes = resolveRawArtBytesSync(context, trackId)
        if (bytes == null || bytes.isEmpty()) {
            synchronized(missingArt) { missingArt.add(trackId) }
            return@withContext null
        }
        val bmp = decodeDownsampledBitmap(bytes, 1024)
        if (bmp != null) {
            artCache.put(trackId, bmp)
            if (notifArtCache.get(trackId) == null) {
                buildBinderSafeNotificationArt(trackId, bytes)
            }
        } else {
            synchronized(missingArt) { missingArt.add(trackId) }
        }
        bmp
    }

    suspend fun extractAmbientColor(context: Context, trackId: Long, fallback: Color): Color {
        val bmp = loadCoverBitmap(context, trackId) ?: return fallback
        val palette = runCatching { Palette.from(bmp).generate() }.getOrNull()
        val swatch = palette?.vibrantSwatch
            ?: palette?.lightVibrantSwatch
            ?: palette?.mutedSwatch
            ?: palette?.dominantSwatch
        return swatch?.rgb?.let { Color(it) } ?: fallback
    }

    fun getCoverBytesForNotification(context: Context, trackId: Long): ByteArray? {
        notifArtCache.get(trackId)?.let { return it }
        if (synchronized(missingArt) { missingArt.contains(trackId) }) return null
        val shouldStart = synchronized(notifArtInFlight) { notifArtInFlight.add(trackId) }
        if (!shouldStart) return null
        scope.launch {
            try {
                val bytes = resolveRawArtBytesSync(context, trackId)
                if (bytes != null && bytes.isNotEmpty()) {
                    buildBinderSafeNotificationArt(trackId, bytes)
                    onArtUpdated()
                } else {
                    synchronized(missingArt) { missingArt.add(trackId) }
                }
            } finally {
                synchronized(notifArtInFlight) { notifArtInFlight.remove(trackId) }
            }
        }
        return null
    }
}
