package com.greendiary.beats.core

import org.json.JSONArray
import org.json.JSONObject
import uniffi.beats_android_ffi.BeatsCoreHandle
import uniffi.beats_android_ffi.FfiAudioSettings
import uniffi.beats_android_ffi.FfiEqState
import uniffi.beats_android_ffi.FfiLoudnessMode
import uniffi.beats_android_ffi.FfiSongSort

data class BackupPlaylist(
    val name: String,
    val trackPaths: List<String>,
)

data class BackupSettings(
    val gapless: Boolean,
    val mono: Boolean = false,
    val crossfadeSec: Float,
    val loudnessMode: String,
    val autoFetchLyrics: Boolean,
    val lyricsSaveSidecar: Boolean,
    val lyricsOffsetSec: Float,
    val lyricsFontSp: Float,
    val lyricsAlignCenter: Boolean,
    val resumeSessionOnStart: Boolean,
    val scanOnStart: Boolean,
    val offlineLyricsOnly: Boolean,
)

data class BackupEq(
    val enabled: Boolean,
    val presetName: String,
    val gainsDb: List<Float>,
    val preampDb: Float,
    val bassBoostPct: Float,
)

data class BeatsBackupPayload(
    val schemaVersion: Int = CURRENT_SCHEMA_VERSION,
    val settings: BackupSettings,
    val eq: BackupEq,
    val favoritePaths: List<String>,
    val playlists: List<BackupPlaylist>,
) {
    companion object {
        const val CURRENT_SCHEMA_VERSION = 1
    }
}

data class BackupRestoreSummary(
    val favoritesRestored: Int,
    val playlistsRestored: Int,
    val tracksMatched: Int,
)

object BeatsBackupManager {
    fun serialize(payload: BeatsBackupPayload): String {
        val root = JSONObject()
        root.put("schemaVersion", payload.schemaVersion)
        root.put(
            "settings",
            JSONObject().apply {
                put("gapless", payload.settings.gapless)
                put("mono", payload.settings.mono)
                put("crossfadeSec", payload.settings.crossfadeSec.toDouble())
                put("loudnessMode", payload.settings.loudnessMode)
                put("autoFetchLyrics", payload.settings.autoFetchLyrics)
                put("lyricsSaveSidecar", payload.settings.lyricsSaveSidecar)
                put("lyricsOffsetSec", payload.settings.lyricsOffsetSec.toDouble())
                put("lyricsFontSp", payload.settings.lyricsFontSp.toDouble())
                put("lyricsAlignCenter", payload.settings.lyricsAlignCenter)
                put("resumeSessionOnStart", payload.settings.resumeSessionOnStart)
                put("scanOnStart", payload.settings.scanOnStart)
                put("offlineLyricsOnly", payload.settings.offlineLyricsOnly)
            },
        )
        root.put(
            "eq",
            JSONObject().apply {
                put("enabled", payload.eq.enabled)
                put("presetName", payload.eq.presetName)
                put("gainsDb", JSONArray().apply { payload.eq.gainsDb.forEach { put(it.toDouble()) } })
                put("preampDb", payload.eq.preampDb.toDouble())
                put("bassBoostPct", payload.eq.bassBoostPct.toDouble())
            },
        )
        root.put("favoritePaths", JSONArray().apply { payload.favoritePaths.forEach { put(it) } })
        root.put(
            "playlists",
            JSONArray().apply {
                payload.playlists.forEach { pl ->
                    put(
                        JSONObject().apply {
                            put("name", pl.name)
                            put("trackPaths", JSONArray().apply { pl.trackPaths.forEach { put(it) } })
                        },
                    )
                }
            },
        )
        return root.toString(2)
    }

    fun parse(rawJson: String): Result<BeatsBackupPayload> = runCatching {
        val root = JSONObject(rawJson)
        val version = root.optInt("schemaVersion", -1)
        require(version in 1..BeatsBackupPayload.CURRENT_SCHEMA_VERSION) {
            "Unsupported backup schemaVersion: $version"
        }
        val sObj = root.getJSONObject("settings")
        val settings = BackupSettings(
            gapless = sObj.optBoolean("gapless", true),
            mono = sObj.optBoolean("mono", false),
            crossfadeSec = sObj.optDouble("crossfadeSec", 0.0).toFloat(),
            loudnessMode = sObj.optString("loudnessMode", "OFF"),
            autoFetchLyrics = sObj.optBoolean("autoFetchLyrics", true),
            lyricsSaveSidecar = sObj.optBoolean("lyricsSaveSidecar", false),
            lyricsOffsetSec = sObj.optDouble("lyricsOffsetSec", 0.0).toFloat(),
            lyricsFontSp = sObj.optDouble("lyricsFontSp", 22.0).toFloat(),
            lyricsAlignCenter = sObj.optBoolean("lyricsAlignCenter", false),
            resumeSessionOnStart = sObj.optBoolean("resumeSessionOnStart", true),
            scanOnStart = sObj.optBoolean("scanOnStart", true),
            offlineLyricsOnly = sObj.optBoolean("offlineLyricsOnly", false),
        )
        val eObj = root.getJSONObject("eq")
        val gainsArr = eObj.optJSONArray("gainsDb")
        val gains = MutableList(10) { idx ->
            if (gainsArr != null && idx < gainsArr.length()) gainsArr.optDouble(idx, 0.0).toFloat() else 0f
        }
        val eq = BackupEq(
            enabled = eObj.optBoolean("enabled", false),
            presetName = eObj.optString("presetName", "Flat"),
            gainsDb = gains,
            preampDb = eObj.optDouble("preampDb", 0.0).toFloat(),
            bassBoostPct = eObj.optDouble("bassBoostPct", 0.0).toFloat(),
        )
        val favArr = root.optJSONArray("favoritePaths") ?: JSONArray()
        val favPaths = buildList {
            for (i in 0 until favArr.length()) {
                val p = favArr.optString(i, "").trim()
                if (p.isNotEmpty()) add(p)
            }
        }
        val plArr = root.optJSONArray("playlists") ?: JSONArray()
        val playlists = buildList {
            for (i in 0 until plArr.length()) {
                val obj = plArr.optJSONObject(i) ?: continue
                val name = obj.optString("name", "").trim()
                if (name.isEmpty()) continue
                val tArr = obj.optJSONArray("trackPaths") ?: JSONArray()
                val paths = buildList {
                    for (j in 0 until tArr.length()) {
                        val tp = tArr.optString(j, "").trim()
                        if (tp.isNotEmpty()) add(tp)
                    }
                }
                add(BackupPlaylist(name = name, trackPaths = paths))
            }
        }
        BeatsBackupPayload(
            schemaVersion = version,
            settings = settings,
            eq = eq,
            favoritePaths = favPaths,
            playlists = playlists,
        )
    }

    fun exportFromCore(core: BeatsCoreHandle, offlineLyricsOnly: Boolean): String {
        val s = core.getAudioSettings()
        val eq = core.getEqState()
        val tracks = core.listTracks(FfiSongSort.TITLE, null)
        val favPaths = tracks.filter { it.favorite }.map { it.path }.distinct()
        val playlists = core.listPlaylists().map { pl ->
            val plTracks = core.getPlaylistTracks(pl.id)
            BackupPlaylist(name = pl.name, trackPaths = plTracks.map { it.path })
        }
        val payload = BeatsBackupPayload(
            settings = BackupSettings(
                gapless = s.gapless,
                mono = s.mono,
                crossfadeSec = s.crossfadeSec,
                loudnessMode = s.loudnessMode.name,
                autoFetchLyrics = s.autoFetchLyrics,
                lyricsSaveSidecar = s.lyricsSaveSidecar,
                lyricsOffsetSec = s.lyricsOffsetSec,
                lyricsFontSp = s.lyricsFontSp,
                lyricsAlignCenter = s.lyricsAlignCenter,
                resumeSessionOnStart = s.resumeSessionOnStart,
                scanOnStart = s.scanOnStart,
                offlineLyricsOnly = offlineLyricsOnly,
            ),
            eq = BackupEq(
                enabled = eq.enabled,
                presetName = eq.presetName,
                gainsDb = eq.gainsDb,
                preampDb = eq.preampDb,
                bassBoostPct = eq.bassBoostPct,
            ),
            favoritePaths = favPaths,
            playlists = playlists,
        )
        return serialize(payload)
    }

    fun importIntoCore(
        core: BeatsCoreHandle,
        rawJson: String,
        onOfflineLyricsOnly: (Boolean) -> Unit,
    ): Result<BackupRestoreSummary> = parse(rawJson).mapCatching { payload ->
        val mode = runCatching { FfiLoudnessMode.valueOf(payload.settings.loudnessMode) }
            .getOrDefault(FfiLoudnessMode.OFF)
        core.updateAudioSettings(
            FfiAudioSettings(
                gapless = payload.settings.gapless,
                mono = payload.settings.mono,
                crossfadeSec = payload.settings.crossfadeSec.coerceIn(0f, 12f),
                loudnessMode = mode,
                autoFetchLyrics = payload.settings.autoFetchLyrics,
                lyricsSaveSidecar = payload.settings.lyricsSaveSidecar,
                lyricsOffsetSec = payload.settings.lyricsOffsetSec.coerceIn(-5f, 5f),
                lyricsFontSp = payload.settings.lyricsFontSp.coerceIn(16f, 30f),
                lyricsAlignCenter = payload.settings.lyricsAlignCenter,
                resumeSessionOnStart = payload.settings.resumeSessionOnStart,
                scanOnStart = payload.settings.scanOnStart,
            ),
        )
        onOfflineLyricsOnly(payload.settings.offlineLyricsOnly)

        core.setEqEnabled(payload.eq.enabled)
        core.setPreampDb(payload.eq.preampDb.coerceIn(-12f, 12f))
        core.setBassBoostPct(payload.eq.bassBoostPct.coerceIn(0f, 100f))
        payload.eq.gainsDb.take(10).forEachIndexed { idx, db ->
            core.setEqBand(idx.toUInt(), db.coerceIn(-12f, 12f))
        }

        val allTracks = core.listTracks(FfiSongSort.TITLE, null)
        val byPath = allTracks.associateBy { it.path }

        var favRestored = 0
        for (path in payload.favoritePaths) {
            val t = byPath[path] ?: continue
            if (!t.favorite) {
                core.toggleFavorite(t.id)
                favRestored++
            }
        }

        val existingPlaylists = core.listPlaylists().associateBy { it.name.lowercase() }
        var plRestored = 0
        var tracksMatched = 0
        for (pl in payload.playlists) {
            val pid = existingPlaylists[pl.name.lowercase()]?.id
                ?: runCatching { core.createPlaylist(pl.name) }.getOrNull()
                ?: continue
            plRestored++
            for (path in pl.trackPaths) {
                val t = byPath[path] ?: continue
                runCatching { core.addTrackToPlaylist(pid, t.id) }
                tracksMatched++
            }
        }

        BackupRestoreSummary(
            favoritesRestored = favRestored,
            playlistsRestored = plRestored,
            tracksMatched = tracksMatched,
        )
    }
}
