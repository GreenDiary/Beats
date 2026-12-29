package com.greendiary.beats.core

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

/**
 * Resolves sidecar cover art (.jpg/.jpeg/.png/.webp) and .lrc lyrics files sitting next to
 * music tracks, supporting both direct filesystem reads (when READ_MEDIA_IMAGES / legacy storage
 * is granted) and Android Storage Access Framework (SAF) persisted folder tree URIs.
 */
object SafSidecarBridge {
    private const val PREFS_NAME = "beats_saf_trees"
    private const val MAX_ART_BYTES = 15 * 1024 * 1024
    private const val MAX_LRC_BYTES = 512 * 1024
    private val ART_EXTENSIONS = setOf("jpg", "jpeg", "png", "webp")
    private val PREFERRED_ART_NAMES = listOf(
        "cover", "folder", "front", "album", "artwork", "thumb", "albumart", "albumartsmall"
    )
    private const val MAX_DIR_CACHE_ENTRIES = 256

    private data class CachedSafFile(val name: String, val nameLower: String, val uri: Uri)

    // Per-folder SAF directory listing cache to avoid repeated binder listFiles() IPC.
    private val dirListingCache = ConcurrentHashMap<String, List<CachedSafFile>>()

    fun clearCache() {
        dirListingCache.clear()
    }

    fun registerFolder(context: Context, fsPath: String, treeUri: Uri) {
        val norm = normalizePath(fsPath)
        if (norm.isEmpty()) return
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(norm, treeUri.toString())
            .apply()
        clearCache()
    }

    fun unregisterFolder(context: Context, fsPath: String) {
        val norm = normalizePath(fsPath)
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .remove(norm)
            .apply()
        clearCache()
    }

    fun findSidecarArtBytes(context: Context, trackFsPath: String): ByteArray? {
        if (trackFsPath.isBlank()) return null
        // Tier 1: Direct filesystem lookup (fast path when READ_MEDIA_IMAGES is granted)
        findSidecarArtDirect(trackFsPath)?.let { return it }
        // Tier 2: SAF DocumentFile lookup via persisted folder tree URI
        return findSidecarArtViaSaf(context, trackFsPath)
    }

    fun findSidecarLrcText(context: Context, trackFsPath: String): String? {
        if (trackFsPath.isBlank()) return null
        val trackFile = File(trackFsPath)
        val stem = trackFile.nameWithoutExtension
        val parent = trackFile.parentFile
        if (parent != null && parent.isDirectory) {
            val lrcFile = File(parent, "$stem.lrc")
            if (lrcFile.isFile && lrcFile.canRead() && lrcFile.length() in 1..MAX_LRC_BYTES) {
                runCatching { return lrcFile.readText(Charsets.UTF_8) }
            }
        }
        val entries = listSafParentFiles(context, trackFsPath) ?: return null
        val targetLower = "$stem.lrc".lowercase(Locale.US)
        val match = entries.firstOrNull { it.nameLower == targetLower } ?: return null
        val bytes = readUriBounded(context, match.uri, MAX_LRC_BYTES) ?: return null
        return bytes.toString(Charsets.UTF_8)
    }

    private fun findSidecarArtDirect(trackFsPath: String): ByteArray? {
        val trackFile = File(trackFsPath)
        val parent = trackFile.parentFile ?: return null
        if (!parent.isDirectory) return null
        val entries = parent.listFiles()?.filter { it.isFile && it.canRead() } ?: return null
        val images = entries.filter { file ->
            file.extension.lowercase(Locale.US) in ART_EXTENSIONS && file.length() in 1..MAX_ART_BYTES
        }
        if (images.isEmpty()) return null

        val stemLower = trackFile.nameWithoutExtension.lowercase(Locale.US)
        val picked = pickBestArtFile(images, stemLower) { it.nameWithoutExtension.lowercase(Locale.US) }
            ?: return null
        return runCatching { picked.readBytes() }.getOrNull()
    }

    private fun listSafParentFiles(context: Context, trackFsPath: String): List<CachedSafFile>? {
        val parentKey = normalizePath(trackFsPath).substringBeforeLast('/', "")
        if (parentKey.isEmpty()) return null
        dirListingCache[parentKey]?.let { return it }
        val parentDoc = resolveParentDocument(context, trackFsPath) ?: return null
        val listed = parentDoc.listFiles().mapNotNull { doc ->
            if (!doc.isFile) return@mapNotNull null
            val name = doc.name ?: return@mapNotNull null
            CachedSafFile(name = name, nameLower = name.lowercase(Locale.US), uri = doc.uri)
        }
        if (dirListingCache.size >= MAX_DIR_CACHE_ENTRIES) {
            dirListingCache.clear()
        }
        dirListingCache[parentKey] = listed
        return listed
    }

    private fun findSidecarArtViaSaf(context: Context, trackFsPath: String): ByteArray? {
        val entries = listSafParentFiles(context, trackFsPath) ?: return null
        val images = entries.filter { entry ->
            val ext = entry.nameLower.substringAfterLast('.', "")
            ext in ART_EXTENSIONS
        }
        if (images.isEmpty()) return null

        val stemLower = File(trackFsPath).nameWithoutExtension.lowercase(Locale.US)
        val picked = pickBestArtFile(images, stemLower) { entry ->
            val n = entry.nameLower
            val dot = n.lastIndexOf('.')
            if (dot > 0) n.substring(0, dot) else n
        } ?: return null
        return readUriBounded(context, picked.uri, MAX_ART_BYTES)
    }

    private fun <T> pickBestArtFile(
        candidates: List<T>,
        trackStemLower: String,
        stemOf: (T) -> String,
    ): T? {
        // 1. Exact track-stem match (e.g. "01 - Track.jpg" for "01 - Track.opus")
        candidates.firstOrNull { stemOf(it) == trackStemLower }?.let { return it }
        // 2. Standard folder art names (cover.jpg, folder.png, front.jpeg, ...)
        for (preferred in PREFERRED_ART_NAMES) {
            candidates.firstOrNull { stemOf(it) == preferred }?.let { return it }
        }
        // 3. Any loose .jpg/.jpeg/.png/.webp image in the same folder
        return candidates.firstOrNull()
    }

    private fun resolveParentDocument(context: Context, trackFsPath: String): DocumentFile? {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val allTrees = prefs.all
        if (allTrees.isEmpty()) return null

        val normTrack = normalizePath(trackFsPath)
        val parentPath = normTrack.substringBeforeLast('/', "")
        if (parentPath.isEmpty()) return null

        // Pick longest matching registered folder root
        var bestRoot: String? = null
        var bestUri: String? = null
        for ((root, uriVal) in allTrees) {
            val uriStr = uriVal as? String ?: continue
            if (parentPath == root || parentPath.startsWith("$root/")) {
                if (bestRoot == null || root.length > bestRoot.length) {
                    bestRoot = root
                    bestUri = uriStr
                }
            }
        }
        val rootPath = bestRoot ?: return null
        val treeUri = runCatching { Uri.parse(bestUri) }.getOrNull() ?: return null
        var doc = DocumentFile.fromTreeUri(context, treeUri) ?: return null

        val rel = if (parentPath == rootPath) "" else parentPath.removePrefix("$rootPath/")
        if (rel.isNotEmpty()) {
            for (segment in rel.split('/')) {
                if (segment.isEmpty()) continue
                doc = doc.findFile(segment) ?: return null
            }
        }
        return if (doc.isDirectory) doc else null
    }

    private fun readUriBounded(context: Context, uri: Uri, maxBytes: Int): ByteArray? {
        return runCatching {
            context.contentResolver.openInputStream(uri)?.use { input ->
                val out = ByteArrayOutputStream()
                val buf = ByteArray(8192)
                var total = 0
                while (true) {
                    val n = input.read(buf)
                    if (n <= 0) break
                    total += n
                    if (total > maxBytes) return@use null
                    out.write(buf, 0, n)
                }
                out.toByteArray()
            }
        }.getOrNull()
    }

    private fun normalizePath(path: String): String =
        path.trim().replace('\\', '/').trimEnd('/')
}
