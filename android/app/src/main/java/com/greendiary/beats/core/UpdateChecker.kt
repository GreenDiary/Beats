package com.greendiary.beats.core

import com.greendiary.beats.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL

data class UpdateInfo(
    val latestTag: String,
    val htmlUrl: String,
    val isNewer: Boolean,
)

object UpdateChecker {
    const val GITHUB_REPO_URL = "https://github.com/GreenDiary/Beats"
    private const val LATEST_API = "https://api.github.com/repos/GreenDiary/Beats/releases/latest"
    private val ALLOWED_HOSTS = setOf("api.github.com", "github.com")
    private const val MAX_RESPONSE_BYTES = 256 * 1024

    suspend fun checkLatest(): Result<UpdateInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val url = URL(LATEST_API)
            require(url.protocol.equals("https", ignoreCase = true) && url.host in ALLOWED_HOSTS) {
                "Blocked untrusted update endpoint"
            }
            val conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                instanceFollowRedirects = false
                connectTimeout = 8000
                readTimeout = 8000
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
                        if (total > MAX_RESPONSE_BYTES) error("Response exceeded safety limit")
                        out.write(buf, 0, n)
                    }
                    out.toString(Charsets.UTF_8.name())
                }
                val json = JSONObject(body)
                val tag = json.optString("tag_name", "").trim()
                val rawUrl = json.optString("html_url", "$GITHUB_REPO_URL/releases").trim()
                val safeUrl = sanitizeGithubUrl(rawUrl)
                UpdateInfo(
                    latestTag = tag.ifEmpty { "v${BuildConfig.VERSION_NAME}" },
                    htmlUrl = safeUrl,
                    isNewer = isRemoteNewer(tag, BuildConfig.VERSION_NAME),
                )
            } finally {
                conn.disconnect()
            }
        }
    }

    private fun sanitizeGithubUrl(raw: String): String {
        val parsed = runCatching { URL(raw) }.getOrNull() ?: return "$GITHUB_REPO_URL/releases"
        return if (parsed.protocol.equals("https", ignoreCase = true) && parsed.host in ALLOWED_HOSTS) {
            raw
        } else {
            "$GITHUB_REPO_URL/releases"
        }
    }

    private fun isRemoteNewer(remoteTag: String, current: String): Boolean {
        val r = parseSemver(remoteTag)
        val c = parseSemver(current)
        for (i in 0..2) {
            if (r[i] != c[i]) return r[i] > c[i]
        }
        return false
    }

    private fun parseSemver(raw: String): IntArray {
        val cleaned = raw.trim().removePrefix("v").removePrefix("V").substringBefore("-")
        val parts = cleaned.split(".")
        return IntArray(3) { idx -> parts.getOrNull(idx)?.toIntOrNull() ?: 0 }
    }
}
