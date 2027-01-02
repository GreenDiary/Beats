package com.greendiary.beats.core

import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.core.content.FileProvider
import com.greendiary.beats.BuildConfig
import java.io.File
import java.text.SimpleDateFormat
import java.util.ArrayDeque
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * Local, opt-in structured JSON diagnostics ring buffer and crash recorder.
 * Preserves Beats' zero-telemetry promise: nothing is ever transmitted unless the user
 * explicitly taps "Export Diagnostics" and shares the generated JSON report.
 */
object BeatsDiagnostics {
    private const val TAG = "BeatsDiag"
    private const val MAX_EVENTS = 200
    private const val CRASH_FILE_NAME = "last_crash.txt"
    private const val EXPORT_FILE_NAME = "beats-diagnostics.json"
    private const val LEGACY_EXPORT_FILE_NAME = "beats-diagnostics.txt"

    data class DiagEvent(
        val timestampUtc: String,
        val level: String,
        val tag: String,
        val message: String,
    )

    private val lock = Any()
    private val events = ArrayDeque<DiagEvent>(MAX_EVENTS)

    @Volatile
    private var crashHandlerInstalled = false

    fun installCrashRecorder(context: Context) {
        if (crashHandlerInstalled) return
        val appCtx = context.applicationContext
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            runCatching {
                val dir = File(appCtx.cacheDir, "diagnostics").apply { mkdirs() }
                val crashFile = File(dir, CRASH_FILE_NAME)
                val trace = buildString {
                    appendLine("UTC: ${utcNow()}")
                    appendLine("App: Beats Android ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
                    appendLine("Thread: ${thread.name}")
                    appendLine(Log.getStackTraceString(throwable))
                }
                crashFile.writeText(trace.take(32 * 1024), Charsets.UTF_8)
            }
            previous?.uncaughtException(thread, throwable)
        }
        crashHandlerInstalled = true
        record("INFO", "Init", "Crash recorder installed")
    }

    fun record(level: String, tag: String, message: String) {
        val entry = DiagEvent(
            timestampUtc = utcNow(),
            level = level,
            tag = tag,
            message = message.take(512),
        )
        synchronized(lock) {
            if (events.size >= MAX_EVENTS) {
                events.removeFirst()
            }
            events.addLast(entry)
        }
    }

    fun recordError(tag: String, message: String, throwable: Throwable? = null) {
        val detail = if (throwable != null) {
            "$message (${throwable.javaClass.simpleName}: ${throwable.message ?: "no detail"})"
        } else {
            message
        }
        record("ERROR", tag, detail)
    }

    fun snapshotEvents(): List<DiagEvent> = synchronized(lock) { events.toList() }

    /**
     * Deletes any previously exported diagnostics report from cacheDir on startup
     * so temporary diagnostic exports do not linger on disk after sharing.
     */
    fun cleanupStaleExports(context: Context) {
        runCatching {
            val dir = File(context.cacheDir, "diagnostics")
            for (name in listOf(EXPORT_FILE_NAME, LEGACY_EXPORT_FILE_NAME)) {
                val f = File(dir, name)
                if (f.isFile) f.delete()
            }
        }
    }

    internal fun clearForTests() {
        synchronized(lock) { events.clear() }
    }

    internal fun formatReport(
        appVersion: String,
        deviceSummary: String,
        summary: Map<String, String>,
        recentEvents: List<DiagEvent>,
        lastCrash: String?,
    ): String = buildString {
        appendLine("{")
        appendLine("  \"schema_version\": 2,")
        appendLine("  \"generated_utc\": ${jsonString(utcNow())},")
        appendLine("  \"app\": {")
        appendLine("    \"name\": \"Beats for Android\",")
        appendLine("    \"version\": ${jsonString(appVersion)},")
        appendLine("    \"platform\": \"android\",")
        appendLine("    \"device\": ${jsonString(deviceSummary)}")
        appendLine("  },")

        if (summary.isEmpty()) {
            appendLine("  \"runtime_state\": {},")
        } else {
            appendLine("  \"runtime_state\": {")
            val entries = summary.entries.toList()
            entries.forEachIndexed { idx, (k, v) ->
                val comma = if (idx + 1 < entries.size) "," else ""
                appendLine("    ${jsonString(k)}: ${jsonString(v)}$comma")
            }
            appendLine("  },")
        }

        if (recentEvents.isEmpty()) {
            appendLine("  \"recent_events\": [],")
        } else {
            appendLine("  \"recent_events\": [")
            recentEvents.forEachIndexed { idx, ev ->
                val comma = if (idx + 1 < recentEvents.size) "," else ""
                appendLine("    {")
                appendLine("      \"timestamp_utc\": ${jsonString(ev.timestampUtc)},")
                appendLine("      \"level\": ${jsonString(ev.level)},")
                appendLine("      \"tag\": ${jsonString(ev.tag)},")
                appendLine("      \"message\": ${jsonString(ev.message)}")
                appendLine("    }$comma")
            }
            appendLine("  ],")
        }

        val crashVal = if (lastCrash.isNullOrBlank()) "null" else jsonString(lastCrash.trim())
        appendLine("  \"last_crash\": $crashVal")
        append("}")
    }

    fun exportAndShare(context: Context, summary: Map<String, String>): Result<Unit> = runCatching {
        val dir = File(context.cacheDir, "diagnostics").apply { mkdirs() }
        val crashFile = File(dir, CRASH_FILE_NAME)
        val lastCrash = if (crashFile.isFile) runCatching { crashFile.readText(Charsets.UTF_8) }.getOrNull() else null
        val device = "${Build.MANUFACTURER} ${Build.MODEL} (Android ${Build.VERSION.RELEASE}, SDK ${Build.VERSION.SDK_INT})"
        val report = formatReport(
            appVersion = "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})",
            deviceSummary = device,
            summary = summary,
            recentEvents = snapshotEvents(),
            lastCrash = lastCrash,
        )
        val outFile = File(dir, EXPORT_FILE_NAME)
        outFile.writeText(report, Charsets.UTF_8)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", outFile)
        val shareIntent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, "Beats Android Diagnostics v${BuildConfig.VERSION_NAME}")
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(Intent.createChooser(shareIntent, "Export Beats Diagnostics").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun jsonString(value: String): String = buildString(value.length + 2) {
        append('"')
        for (ch in value) {
            when (ch) {
                '"' -> append("\\\"")
                '\\' -> append("\\\\")
                '\b' -> append("\\b")
                '\u000C' -> append("\\f")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> {
                    if (ch.code < 0x20) {
                        append(String.format(Locale.US, "\\u%04x", ch.code))
                    } else {
                        append(ch)
                    }
                }
            }
        }
        append('"')
    }

    private fun utcNow(): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
        fmt.timeZone = TimeZone.getTimeZone("UTC")
        return fmt.format(Date())
    }
}
