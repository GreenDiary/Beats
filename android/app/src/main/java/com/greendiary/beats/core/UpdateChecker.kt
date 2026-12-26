package com.greendiary.beats.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

data class ReleaseUpdateInfo(
    val latestTag: String,
    val releaseUrl: String,
    val apkDownloadUrl: String?,
    val notes: String,
    val hasUpdate: Boolean,
)

object UpdateChecker {
    private const val RELEASES_API = "https://api.github.com/repos/GreenDiary/Beats/releases/latest"

    suspend fun checkLatest(currentVersion: String): Result<ReleaseUpdateInfo> =
        withContext(Dispatchers.IO) {
            runCatching {
                val conn = (URL(RELEASES_API).openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    connectTimeout = 8_000
                    readTimeout = 8_000
                    setRequestProperty("Accept", "application/vnd.github+json")
                    setRequestProperty("User-Agent", "Beats-Android/$currentVersion")
                }
                val code = conn.responseCode
                if (code !in 200..299) {
                    error("GitHub API returned HTTP $code")
                }
                val body = conn.inputStream.bufferedReader().use { it.readText() }
                conn.disconnect()

                val json = JSONObject(body)
                val tag = json.optString("tag_name", "").trim()
                val htmlUrl = json.optString("html_url", "https://github.com/GreenDiary/Beats/releases")
                val notes = json.optString("body", "").take(600)
                var apkUrl: String? = null
                val assets = json.optJSONArray("assets")
                if (assets != null) {
                    for (i in 0 until assets.length()) {
                        val a = assets.getJSONObject(i)
                        val name = a.optString("name", "")
                        if (name.endsWith(".apk", ignoreCase = true)) {
                            apkUrl = a.optString("browser_download_url", null)
                            break
                        }
                    }
                }
                val cleanLatest = tag.removePrefix("v").removePrefix("V")
                val cleanCur = currentVersion.removePrefix("v").removePrefix("V").substringBefore("-")
                val hasUpdate = cleanLatest.isNotEmpty() && cleanLatest != cleanCur
                ReleaseUpdateInfo(
                    latestTag = tag.ifEmpty { "Unknown" },
                    releaseUrl = htmlUrl,
                    apkDownloadUrl = apkUrl,
                    notes = notes,
                    hasUpdate = hasUpdate,
                )
            }
        }
}
