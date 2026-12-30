package com.greendiary.beats.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BeatsBackupManagerTest {
    @Test
    fun roundTripSerializationPreservesAllFields() {
        val original = BeatsBackupPayload(
            settings = BackupSettings(
                gapless = true,
                mono = true,
                crossfadeSec = 3f,
                loudnessMode = "SMART_LUFS",
                autoFetchLyrics = false,
                lyricsSaveSidecar = true,
                lyricsOffsetSec = -0.5f,
                lyricsFontSp = 24f,
                lyricsAlignCenter = true,
                resumeSessionOnStart = true,
                scanOnStart = false,
                offlineLyricsOnly = true,
            ),
            eq = BackupEq(
                enabled = true,
                presetName = "Rock",
                gainsDb = listOf(4f, 3f, 1f, 0f, -1f, 0f, 2f, 3f, 4f, 4f),
                preampDb = -2f,
                bassBoostPct = 35f,
            ),
            favoritePaths = listOf("/storage/emulated/0/Music/song1.flac"),
            playlists = listOf(
                BackupPlaylist(
                    name = "Late Night",
                    trackPaths = listOf(
                        "/storage/emulated/0/Music/song1.flac",
                        "/storage/emulated/0/Music/song2.mp3",
                    ),
                ),
            ),
        )

        val json = BeatsBackupManager.serialize(original)
        val parsed = BeatsBackupManager.parse(json).getOrThrow()

        assertEquals(original.schemaVersion, parsed.schemaVersion)
        assertEquals(original.settings, parsed.settings)
        assertEquals(original.eq, parsed.eq)
        assertEquals(original.favoritePaths, parsed.favoritePaths)
        assertEquals(original.playlists, parsed.playlists)
    }

    @Test
    fun rejectsUnsupportedFutureSchemaVersion() {
        val futureJson = """{"schemaVersion": 99, "settings": {}, "eq": {}}"""
        val result = BeatsBackupManager.parse(futureJson)
        assertTrue(result.isFailure)
    }

    @Test
    fun rejectsMalformedJson() {
        val result = BeatsBackupManager.parse("{not valid json")
        assertTrue(result.isFailure)
    }
}
