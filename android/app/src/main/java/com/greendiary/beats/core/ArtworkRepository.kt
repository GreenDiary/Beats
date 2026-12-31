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
import java.util.concurrent.ConcurrentHashMap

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
    // Pinned 3-slot RAM window (Previous / Current / Next) immune to LruCache eviction
    // so Now Playing cover-art swipes render on frame 0 with zero placeholder flash.
    private val pinnedNeighbors = ConcurrentHashMap<Long, Bitmap>()
    @Volatile private var pinnedWindow: Set<Long> = emptySet()
    private val prefetchInFlight = HashSet<Long>()
    private val missingArt = HashSet<Long>()
    private val maxMissingArtEntries = 2048

    private fun markMissingArt(trackId: Long) {
        synchronized(missingArt) {
            if (missingArt.size >= maxMissingArtEntries) {
                missingArt.clear()
            }
            missingArt.add(trackId)
        }
    }
    private val notifArtInFlight = HashSet<Long>()

    fun getCachedBitmap(trackId: Long): Bitmap? =
        pinnedNeighbors[trackId] ?: artCache.get(trackId)

    fun prefetchNeighbors(context: Context, trackIds: List<Long>) {
        val desired = trackIds.distinct().take(3)
        val desiredSet = desired.toSet()
        pinnedWindow = desiredSet
        pinnedNeighbors.keys.retainAll(desiredSet)

        for (id in desired) {
            val cached = pinnedNeighbors[id] ?: artCache.get(id)
            if (cached != null) {
                pinnedNeighbors[id] = cached
                continue
            }
            if (synchronized(missingArt) { missingArt.contains(id) }) continue
            val shouldStart = synchronized(prefetchInFlight) { prefetchInFlight.add(id) }
            if (!shouldStart) continue
            scope.launch(Dispatchers.IO) {
                try {
                    val bmp = loadCoverBitmap(context, id)
                    if (bmp != null && pinnedWindow.contains(id)) {
                        pinnedNeighbors[id] = bmp
                    }
                } finally {
                    synchronized(prefetchInFlight) { prefetchInFlight.remove(id) }
                }
            }
        }
    }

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
            markMissingArt(trackId)
            return@withContext null
        }
        val bmp = decodeDownsampledBitmap(bytes, 1024)
        if (bmp != null) {
            artCache.put(trackId, bmp)
            if (notifArtCache.get(trackId) == null) {
                buildBinderSafeNotificationArt(trackId, bytes)
            }
        } else {
            markMissingArt(trackId)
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
                    markMissingArt(trackId)
                }
            } finally {
                synchronized(notifArtInFlight) { notifArtInFlight.remove(trackId) }
            }
        }
        return null
    }
}
