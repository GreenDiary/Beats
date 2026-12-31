package com.greendiary.beats.core

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.core.content.FileProvider
import com.greendiary.beats.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

data class UpdateInfo(
    val latestTag: String,
    val htmlUrl: String,
    val isNewer: Boolean,
    val apkDownloadUrl: String? = null,
    val apkSizeBytes: Long = 0L,
    val hasAndroidRelease: Boolean = true,
    val apkSha256: String? = null,
)

enum class InstallLaunchResult {
    LAUNCHED_INSTALLER,
    NEEDS_UNKNOWN_SOURCES_PERMISSION,
    VERIFICATION_FAILED,
    FAILED,
}

object UpdateChecker {
    const val GITHUB_REPO_URL = "https://github.com/GreenDiary/Beats"
    const val ANDROID_TAG_PREFIX = "android-v"
    private const val RELEASES_LIST_API = "https://api.github.com/repos/GreenDiary/Beats/releases?per_page=20"
    private val ALLOWED_API_HOSTS = setOf("api.github.com", "github.com")
    private val ALLOWED_DOWNLOAD_HOSTS = setOf(
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
        "github-releases.githubusercontent.com",
    )
    private const val MAX_API_RESPONSE_BYTES = 512 * 1024
    private const val MAX_APK_BYTES = 150L * 1024L * 1024L
    private const val MAX_REDIRECTS = 5

    /**
     * Reclaims disk space by deleting any leftover downloaded APK / partial files
     * in `cacheDir/updates/` after an update finishes or on cold app startup.
     */
    fun cleanupStaleUpdates(context: Context) {
        runCatching {
            val updatesDir = File(context.cacheDir, "updates")
            if (updatesDir.isDirectory) {
                updatesDir.listFiles()?.forEach { runCatching { it.delete() } }
            }
        }
    }

    /**
     * Queries GitHub Releases for the newest non-draft `android-v*` release (independent of
     * Windows `v*` releases so both platforms can ship on their own schedules without colliding).
     */
    suspend fun checkLatest(): Result<UpdateInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val url = URL(RELEASES_LIST_API)
            require(url.protocol.equals("https", ignoreCase = true) && url.host in ALLOWED_API_HOSTS) {
                "Blocked untrusted update endpoint"
            }
            val conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                instanceFollowRedirects = false
                connectTimeout = 8000
                readTimeout = 10000
                setRequestProperty("Accept", "application/vnd.github+json")
                setRequestProperty("User-Agent", "Beats-Android/${BuildConfig.VERSION_NAME}")
            }
            try {
                val code = conn.responseCode
                if (code !in 200..299) {
                    error("GitHub API returned HTTP $code")
                }
                val body = conn.inputStream.use { input ->
                    val out = ByteArrayOutputStream()
                    val buf = ByteArray(4096)
                    var total = 0
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        total += n
                        if (total > MAX_API_RESPONSE_BYTES) error("Response exceeded safety limit")
                        out.write(buf, 0, n)
                    }
                    out.toString(Charsets.UTF_8.name())
                }
                val releases = JSONArray(body)
                var bestRelease: JSONObject? = null
                var bestTag = ""
                var bestSemver: IntArray? = null

                for (i in 0 until releases.length()) {
                    val rel = releases.optJSONObject(i) ?: continue
                    if (rel.optBoolean("draft", false)) continue
                    val tag = rel.optString("tag_name", "").trim()
                    if (!tag.startsWith(ANDROID_TAG_PREFIX, ignoreCase = true)) continue
                    val sv = parseSemver(tag)
                    if (bestSemver == null || compareSemver(sv, bestSemver) > 0) {
                        bestSemver = sv
                        bestTag = tag
                        bestRelease = rel
                    }
                }

                if (bestRelease == null) {
                    return@runCatching UpdateInfo(
                        latestTag = "$ANDROID_TAG_PREFIX${BuildConfig.VERSION_NAME}",
                        htmlUrl = "$GITHUB_REPO_URL/releases",
                        isNewer = false,
                        apkDownloadUrl = null,
                        apkSizeBytes = 0L,
                        hasAndroidRelease = false,
                    )
                }

                val rawUrl = bestRelease.optString("html_url", "$GITHUB_REPO_URL/releases").trim()
                val safeUrl = sanitizeGithubUrl(rawUrl)
                val (apkUrl, apkSize) = findApkAsset(bestRelease)
                val releaseBody = bestRelease.optString("body", "")
                val expectedSha256 = extractSha256FromReleaseBody(releaseBody)

                UpdateInfo(
                    latestTag = bestTag,
                    htmlUrl = safeUrl,
                    isNewer = isRemoteNewer(bestTag, BuildConfig.VERSION_NAME),
                    apkDownloadUrl = apkUrl,
                    apkSizeBytes = apkSize,
                    hasAndroidRelease = true,
                    apkSha256 = expectedSha256,
                )
            } finally {
                conn.disconnect()
            }
        }
    }

    /**
     * Downloads a verified GitHub Release APK into `cacheDir/updates/`, validating HTTPS hosts
     * across every redirect hop, file size, and ZIP/APK magic header (`PK\x03\x04`).
     */
    suspend fun downloadApk(
        context: Context,
        downloadUrl: String,
        expectedSize: Long,
        expectedSha256: String? = null,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val updatesDir = File(context.cacheDir, "updates").apply { mkdirs() }
            updatesDir.listFiles()?.forEach { runCatching { it.delete() } }
            val tmpFile = File(updatesDir, "beats-update.apk.part")
            val finalFile = File(updatesDir, "beats-update.apk")

            var currentUrl = downloadUrl
            var conn: HttpURLConnection? = null
            var hops = 0
            while (hops <= MAX_REDIRECTS) {
                val parsed = URL(currentUrl)
                require(
                    parsed.protocol.equals("https", ignoreCase = true) &&
                        parsed.host in ALLOWED_DOWNLOAD_HOSTS
                ) {
                    "Blocked untrusted APK download host: ${parsed.host}"
                }
                val c = (parsed.openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    instanceFollowRedirects = false
                    connectTimeout = 10000
                    readTimeout = 20000
                    setRequestProperty("User-Agent", "Beats-Android/${BuildConfig.VERSION_NAME}")
                }
                val code = c.responseCode
                if (code in setOf(301, 302, 303, 307, 308)) {
                    val loc = c.getHeaderField("Location")
                    c.disconnect()
                    require(!loc.isNullOrBlank()) { "Redirect missing Location header" }
                    currentUrl = URL(parsed, loc).toString()
                    hops++
                    continue
                }
                if (code !in 200..299) {
                    c.disconnect()
                    error("APK download failed with HTTP $code")
                }
                conn = c
                break
            }
            val activeConn = conn ?: error("Too many redirects while downloading APK")
            try {
                val totalBytes = when {
                    expectedSize > 0L -> expectedSize
                    activeConn.contentLengthLong > 0L -> activeConn.contentLengthLong
                    else -> -1L
                }
                if (totalBytes > MAX_APK_BYTES) {
                    error("APK exceeds maximum allowed size")
                }
                var downloaded = 0L
                var lastPct = -1
                val header = ByteArray(4)
                var headerRead = 0
                val sha256 = MessageDigest.getInstance("SHA-256")
                activeConn.inputStream.use { input ->
                    FileOutputStream(tmpFile).use { output ->
                        val buf = ByteArray(16 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            if (headerRead < 4) {
                                val take = minOf(4 - headerRead, n)
                                System.arraycopy(buf, 0, header, headerRead, take)
                                headerRead += take
                            }
                            sha256.update(buf, 0, n)
                            downloaded += n
                            if (downloaded > MAX_APK_BYTES) {
                                error("Downloaded APK exceeded safety limit")
                            }
                            output.write(buf, 0, n)
                            if (totalBytes > 0L) {
                                val frac = (downloaded.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f)
                                val pct = (frac * 100f).toInt()
                                if (pct != lastPct) {
                                    lastPct = pct
                                    onProgress(frac)
                                }
                            }
                        }
                    }
                }
                if (headerRead < 4 ||
                    header[0] != 0x50.toByte() ||
                    header[1] != 0x4B.toByte() ||
                    header[2] != 0x03.toByte() ||
                    header[3] != 0x04.toByte()
                ) {
                    tmpFile.delete()
                    error("Downloaded file is not a valid APK archive")
                }
                if (expectedSize > 0L && downloaded != expectedSize) {
                    tmpFile.delete()
                    error("APK size mismatch (got $downloaded, expected $expectedSize)")
                }
                val expectedClean = expectedSha256?.trim().orEmpty()
                if (!isValidSha256Hex(expectedClean)) {
                    tmpFile.delete()
                    error("Release is missing a verified APK SHA-256 digest")
                }
                val actualSha256 = bytesToHex(sha256.digest())
                if (!actualSha256.equals(expectedClean, ignoreCase = true)) {
                    tmpFile.delete()
                    error("APK SHA-256 digest mismatch")
                }
                if (finalFile.exists()) finalFile.delete()
                if (!tmpFile.renameTo(finalFile)) {
                    tmpFile.copyTo(finalFile, overwrite = true)
                    tmpFile.delete()
                }
                onProgress(1f)
                finalFile
            } finally {
                activeConn.disconnect()
            }
        }
    }

    /**
     * Launches Android's system package installer for a downloaded APK via FileProvider.
     * If "Install unknown apps" is not yet granted for Beats, opens the per-app permission screen.
     */
    /**
     * Verifies the downloaded APK's package name, strictly higher versionCode, and signing
     * certificate fingerprint against the currently installed Beats package.
     */
    fun verifyApkIntegrity(context: Context, apkFile: File): Result<Unit> = runCatching {
        require(apkFile.exists() && apkFile.length() > 0L) { "APK file missing" }
        val pm = context.packageManager
        val flags = PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong())
        val installed = pm.getPackageInfo(context.packageName, flags)
        val candidate = pm.getPackageArchiveInfo(apkFile.absolutePath, flags)
            ?: error("Could not parse downloaded APK metadata")
        require(candidate.packageName == context.packageName) {
            "APK package mismatch: ${candidate.packageName}"
        }
        require(isVersionCodeUpgrade(installed.longVersionCode, candidate.longVersionCode)) {
            "APK versionCode (${candidate.longVersionCode}) is not newer than installed (${installed.longVersionCode})"
        }
        val installedSigners = installed.signingInfo?.apkContentsSigners
            ?.map { sha256Hex(it.toByteArray()) }?.toSet().orEmpty()
        val candidateSigners = candidate.signingInfo?.apkContentsSigners
            ?.map { sha256Hex(it.toByteArray()) }?.toSet().orEmpty()
        require(signerDigestsMatch(installedSigners, candidateSigners)) {
            "APK signing certificate does not match installed app"
        }
    }

    fun installApk(context: Context, apkFile: File): InstallLaunchResult {
        if (!apkFile.exists()) return InstallLaunchResult.FAILED
        if (verifyApkIntegrity(context, apkFile).isFailure) {
            runCatching { apkFile.delete() }
            return InstallLaunchResult.VERIFICATION_FAILED
        }
        if (!context.packageManager.canRequestPackageInstalls()) {
            val settingsIntent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${context.packageName}"),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            return if (runCatching { context.startActivity(settingsIntent) }.isSuccess) {
                InstallLaunchResult.NEEDS_UNKNOWN_SOURCES_PERMISSION
            } else {
                InstallLaunchResult.FAILED
            }
        }
        return runCatching {
            val uri = FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                apkFile,
            )
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
            InstallLaunchResult.LAUNCHED_INSTALLER
        }.getOrElse { InstallLaunchResult.FAILED }
    }

    private fun findApkAsset(release: JSONObject): Pair<String?, Long> {
        val assets = release.optJSONArray("assets") ?: return null to 0L
        for (i in 0 until assets.length()) {
            val asset = assets.optJSONObject(i) ?: continue
            val name = asset.optString("name", "").trim()
            if (!name.endsWith(".apk", ignoreCase = true)) continue
            val rawDl = asset.optString("browser_download_url", "").trim()
            val parsed = runCatching { URL(rawDl) }.getOrNull() ?: continue
            if (parsed.protocol.equals("https", ignoreCase = true) && parsed.host in ALLOWED_DOWNLOAD_HOSTS) {
                return rawDl to asset.optLong("size", 0L)
            }
        }
        return null to 0L
    }

    private fun sanitizeGithubUrl(raw: String): String {
        val parsed = runCatching { URL(raw) }.getOrNull() ?: return "$GITHUB_REPO_URL/releases"
        return if (parsed.protocol.equals("https", ignoreCase = true) && parsed.host in ALLOWED_API_HOSTS) {
            raw
        } else {
            "$GITHUB_REPO_URL/releases"
        }
    }

    internal fun isRemoteNewer(remoteTag: String, current: String): Boolean {
        return compareSemver(parseSemver(remoteTag), parseSemver(current)) > 0
    }

    internal fun compareSemver(a: IntArray, b: IntArray): Int {
        for (i in 0..2) {
            if (a[i] != b[i]) return a[i].compareTo(b[i])
        }
        return 0
    }

    internal fun parseSemver(raw: String): IntArray {
        val trimmed = raw.trim()
        val stripped = when {
            trimmed.startsWith(ANDROID_TAG_PREFIX, ignoreCase = true) ->
                trimmed.substring(ANDROID_TAG_PREFIX.length)
            trimmed.startsWith("v", ignoreCase = true) ->
                trimmed.substring(1)
            else -> trimmed
        }
        val core = stripped.substringBefore("-")
        val parts = core.split(".")
        return IntArray(3) { idx -> parts.getOrNull(idx)?.toIntOrNull() ?: 0 }
    }

    internal fun isVersionCodeUpgrade(installedCode: Long, candidateCode: Long): Boolean =
        candidateCode > installedCode

    internal fun signerDigestsMatch(installed: Set<String>, candidate: Set<String>): Boolean =
        installed.isNotEmpty() && candidate.isNotEmpty() && installed.intersect(candidate).isNotEmpty()

    internal fun isValidSha256Hex(value: String): Boolean =
        value.length == 64 && value.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }

    internal fun extractSha256FromReleaseBody(body: String): String? {
        val regex = Regex("""(?i)sha-?256\s*[:=]\s*`?([0-9a-f]{64})`?""")
        return regex.find(body)?.groupValues?.getOrNull(1)?.uppercase()
    }

    private fun sha256Hex(bytes: ByteArray): String =
        bytesToHex(MessageDigest.getInstance("SHA-256").digest(bytes))

    private fun bytesToHex(bytes: ByteArray): String =
        bytes.joinToString("") { "%02X".format(it) }
}
