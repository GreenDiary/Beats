package com.greendiary.beats.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.beats_android_ffi.FfiAlbumSummary
import uniffi.beats_android_ffi.FfiArtistSummary
import uniffi.beats_android_ffi.FfiFolderSummary
import uniffi.beats_android_ffi.FfiGenreSummary
import uniffi.beats_android_ffi.FfiPlaylist
import uniffi.beats_android_ffi.FfiSearchResults
import uniffi.beats_android_ffi.FfiSmartList
import uniffi.beats_android_ffi.FfiSongSort
import uniffi.beats_android_ffi.FfiTrack

/**
 * Off-main-thread repository for all SQLite / Rust library read queries so Jetpack Compose
 * composition never performs blocking disk I/O on the main thread.
 */
object LibraryRepository {
    suspend fun listPlaylists(): List<FfiPlaylist> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listPlaylists() }.getOrDefault(emptyList())
    }

    suspend fun listAlbums(): List<FfiAlbumSummary> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listAlbums() }.getOrDefault(emptyList())
    }

    suspend fun listArtists(): List<FfiArtistSummary> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listArtists() }.getOrDefault(emptyList())
    }

    suspend fun listGenres(): List<FfiGenreSummary> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listGenres() }.getOrDefault(emptyList())
    }

    suspend fun listFolders(): List<FfiFolderSummary> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listFolders() }.getOrDefault(emptyList())
    }

    suspend fun listTracks(sort: FfiSongSort, filter: String?): List<FfiTrack> =
        withContext(Dispatchers.IO) {
            if (!BeatsCoreHolder.isReady) emptyList()
            else runCatching { BeatsCoreHolder.core.listTracks(sort, filter) }.getOrDefault(emptyList())
        }

    suspend fun listSmartList(kind: FfiSmartList): List<FfiTrack> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listSmartList(kind) }.getOrDefault(emptyList())
    }

    suspend fun listAlbumTracks(album: String, albumArtist: String): List<FfiTrack> =
        withContext(Dispatchers.IO) {
            if (!BeatsCoreHolder.isReady) emptyList()
            else runCatching { BeatsCoreHolder.core.listAlbumTracks(album, albumArtist) }
                .getOrDefault(emptyList())
        }

    suspend fun listArtistTracks(artist: String): List<FfiTrack> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listArtistTracks(artist) }.getOrDefault(emptyList())
    }

    suspend fun listGenreTracks(genre: String): List<FfiTrack> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.listGenreTracks(genre) }.getOrDefault(emptyList())
    }

    suspend fun getPlaylistTracks(playlistId: Long): List<FfiTrack> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching { BeatsCoreHolder.core.getPlaylistTracks(playlistId) }.getOrDefault(emptyList())
    }

    suspend fun getPlaylistFirstTrackId(playlistId: Long): Long? = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) null
        else runCatching { BeatsCoreHolder.core.getPlaylistTracks(playlistId).firstOrNull()?.id }.getOrNull()
    }

    suspend fun getSmartListFirstTrackId(kind: FfiSmartList): Long? = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) null
        else runCatching { BeatsCoreHolder.core.listSmartList(kind).firstOrNull()?.id }.getOrNull()
    }

    suspend fun getSmartListCount(kind: FfiSmartList): Int = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) 0
        else runCatching { BeatsCoreHolder.core.listSmartList(kind).size }.getOrDefault(0)
    }

    suspend fun searchLibrary(query: String): FfiSearchResults? = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady || query.isBlank()) null
        else runCatching { BeatsCoreHolder.core.searchLibrary(query) }.getOrNull()
    }

    suspend fun listEqPresets(): List<String> = withContext(Dispatchers.IO) {
        if (!BeatsCoreHolder.isReady) emptyList()
        else runCatching {
            BeatsCoreHolder.core.listEqPresets().filterNot { it.equals("Flat", ignoreCase = true) }
        }.getOrDefault(emptyList())
    }
}
