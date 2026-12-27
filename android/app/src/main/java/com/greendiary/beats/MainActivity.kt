package com.greendiary.beats

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.service.BeatsPlaybackService
import com.greendiary.beats.ui.components.AmbientObsidianSurface
import com.greendiary.beats.ui.components.BeatsBottomNav
import com.greendiary.beats.ui.components.BeatsRootTab
import com.greendiary.beats.ui.components.MiniPlayerBar
import com.greendiary.beats.ui.components.TrackActionSheet
import com.greendiary.beats.ui.screens.DetailTarget
import com.greendiary.beats.ui.screens.EqualizerBottomSheet
import com.greendiary.beats.ui.screens.HomeScreen
import com.greendiary.beats.ui.screens.LibraryScreen
import com.greendiary.beats.ui.screens.LibrarySubTab
import com.greendiary.beats.ui.screens.NowPlayingOverlay
import com.greendiary.beats.ui.screens.QueueSheet
import com.greendiary.beats.ui.screens.SearchScreen
import com.greendiary.beats.ui.screens.SettingsScreen
import com.greendiary.beats.ui.theme.BeatsColors
import com.greendiary.beats.ui.theme.BeatsTheme
import uniffi.beats_android_ffi.FfiTrack

class MainActivity : ComponentActivity() {
    private var pendingExportPlaylistId: Long? = null

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { _ ->
        if (BeatsCoreHolder.isReady) BeatsCoreHolder.core.startRescan()
    }

    private val folderPickerLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri: Uri? ->
        if (uri != null && BeatsCoreHolder.isReady) {
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
            val resolved = resolveTreeUriToPath(uri)
            if (resolved != null) {
                runCatching { BeatsCoreHolder.core.addFolder(resolved) }
                BeatsCoreHolder.refreshLibrary()
            }
        }
    }

    private val m3uImportLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri != null && BeatsCoreHolder.isReady) {
            runCatching {
                val text = contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() } ?: return@runCatching
                val name = uri.lastPathSegment?.substringAfterLast('/')?.substringBeforeLast('.') ?: "Imported Playlist"
                BeatsCoreHolder.core.importM3u(text, name)
                BeatsCoreHolder.refreshLibrary()
            }
        }
    }

    private val m3uExportLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("audio/x-mpegurl")
    ) { uri: Uri? ->
        val pid = pendingExportPlaylistId
        pendingExportPlaylistId = null
        if (uri != null && pid != null && BeatsCoreHolder.isReady) {
            runCatching {
                val m3u = BeatsCoreHolder.core.exportM3u8(pid)
                contentResolver.openOutputStream(uri)?.bufferedWriter()?.use { it.write(m3u) }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        BeatsCoreHolder.ensureInit(this)
        if (BeatsCoreHolder.isReady) {
            runCatching { startService(Intent(this, BeatsPlaybackService::class.java)) }
            requestRuntimePermissions()
        }

        setContent {
            BeatsTheme {
                val startupErr = BeatsCoreHolder.initError
                if (startupErr != null || !BeatsCoreHolder.isReady) {
                    val errText = startupErr ?: "Unknown startup error"
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(BeatsColors.VoidBlack)
                            .verticalScroll(rememberScrollState())
                            .padding(20.dp),
                    ) {
                        Spacer(Modifier.height(36.dp))
                        Text("Beats Startup Diagnostic", color = BeatsColors.MutedRose, fontSize = 20.sp)
                        Spacer(Modifier.height(10.dp))
                        Button(onClick = {
                            val cm = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
                            cm.setPrimaryClip(ClipData.newPlainText("Beats Crash", errText))
                        }) { Text("Copy Error Log") }
                        Spacer(Modifier.height(12.dp))
                        Text(errText, color = Color.White, fontSize = 11.sp)
                    }
                    return@BeatsTheme
                }

                var activeTab by remember { mutableStateOf(BeatsRootTab.Home) }
                var librarySubTab by remember { mutableStateOf(LibrarySubTab.Songs) }
                var detailTarget by remember { mutableStateOf<DetailTarget?>(null) }
                var showNowPlaying by remember { mutableStateOf(false) }
                var showQueue by remember { mutableStateOf(false) }
                var showEqSheet by remember { mutableStateOf(false) }
                var actionTrack by remember { mutableStateOf<FfiTrack?>(null) }

                val snapshot by BeatsCoreHolder.playback.collectAsState()
                val posSec by BeatsCoreHolder.positionSec.collectAsState()
                val ambientColor by BeatsCoreHolder.ambientColor.collectAsState()
                val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
                val snackbarHostState = remember { SnackbarHostState() }

                LaunchedEffect(Unit) {
                    BeatsCoreHolder.toast.collect { msg ->
                        snackbarHostState.showSnackbar(msg)
                    }
                }

                BackHandler(enabled = showNowPlaying || detailTarget != null) {
                    if (showNowPlaying) {
                        showNowPlaying = false
                    } else if (detailTarget != null) {
                        detailTarget = null
                    }
                }

                Box(modifier = Modifier.fillMaxSize().background(BeatsColors.VoidBlack)) {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .statusBarsPadding(),
                    ) {
                        // Floating Obsidian #121212 Surface with Dynamic Cover-Art Ambient Glow
                        AmbientObsidianSurface(
                            ambientColor = ambientColor,
                            modifier = Modifier.weight(1f),
                        ) {
                            when (activeTab) {
                                BeatsRootTab.Home -> HomeScreen(
                                    onOpenDetail = {
                                        detailTarget = it
                                        activeTab = BeatsRootTab.Library
                                    },
                                    onSeeAllSongs = {
                                        librarySubTab = LibrarySubTab.Songs
                                        detailTarget = null
                                        activeTab = BeatsRootTab.Library
                                    },
                                    onTrackMore = { actionTrack = it },
                                )

                                BeatsRootTab.Library -> LibraryScreen(
                                    detailTarget = detailTarget,
                                    initialSubTab = librarySubTab,
                                    onOpenDetail = { detailTarget = it },
                                    onCloseDetail = { detailTarget = null },
                                    onPickFolder = { folderPickerLauncher.launch(null) },
                                    onImportM3u = { m3uImportLauncher.launch(arrayOf("*/*")) },
                                    onExportM3u = { pid, name ->
                                        pendingExportPlaylistId = pid
                                        m3uExportLauncher.launch("${name.ifBlank { "playlist" }}.m3u8")
                                    },
                                    onTrackMore = { actionTrack = it },
                                )

                                BeatsRootTab.Search -> SearchScreen(
                                    onOpenDetail = {
                                        detailTarget = it
                                        activeTab = BeatsRootTab.Library
                                    },
                                    onTrackMore = { actionTrack = it },
                                )

                                BeatsRootTab.Settings -> SettingsScreen(
                                    onPickFolder = { folderPickerLauncher.launch(null) },
                                    onOpenEqSheet = { showEqSheet = true },
                                )
                            }
                        }

                        // Persistent Floating Mini-Player
                        MiniPlayerBar(
                            snapshot = snapshot,
                            positionSec = posSec,
                            ambientColor = ambientColor,
                            onOpenNowPlaying = { showNowPlaying = true },
                            onTogglePlay = { BeatsCoreHolder.togglePlayPause() },
                            onToggleFavorite = { BeatsCoreHolder.core.toggleFavorite(it) },
                        )

                        // 4-Destination Bottom Navigation with Signal Green top indicator
                        BeatsBottomNav(
                            activeTab = activeTab,
                            onSelectTab = { tab ->
                                activeTab = tab
                                if (tab != BeatsRootTab.Library) detailTarget = null
                            },
                        )
                    }

                    // Full-Bleed Now Playing Overlay
                    if (showNowPlaying && snapshot.currentTrack != null) {
                        NowPlayingOverlay(
                            onClose = { showNowPlaying = false },
                            onOpenQueue = { showQueue = true },
                            onOpenEq = { showEqSheet = true },
                            onTrackMore = { actionTrack = it },
                        )
                    }

                    // Live Queue Bottom Sheet
                    if (showQueue) {
                        QueueSheet(onDismiss = { showQueue = false })
                    }

                    // 10-Band EQ Bottom Sheet
                    if (showEqSheet) {
                        EqualizerBottomSheet(onDismiss = { showEqSheet = false })
                    }

                    // Track ⋮ Action Sheet
                    actionTrack?.let { t ->
                        val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }
                        val currentPlaylistId = (detailTarget as? DetailTarget.Playlist)?.playlistId
                        TrackActionSheet(
                            track = t,
                            playlists = playlists,
                            currentPlaylistId = currentPlaylistId,
                            onDismiss = { actionTrack = null },
                            onPlayNext = { BeatsCoreHolder.core.playNext(t.id) },
                            onEnqueue = { BeatsCoreHolder.core.enqueueTrack(t.id) },
                            onToggleFavorite = { BeatsCoreHolder.core.toggleFavorite(t.id) },
                            onAddToPlaylist = { pid ->
                                runCatching { BeatsCoreHolder.core.addTrackToPlaylist(pid, t.id) }
                                BeatsCoreHolder.refreshLibrary()
                            },
                            onGoToAlbum = {
                                showNowPlaying = false
                                detailTarget = DetailTarget.Album(t.album, t.albumArtist.ifBlank { t.artist })
                                activeTab = BeatsRootTab.Library
                            },
                            onGoToArtist = {
                                showNowPlaying = false
                                detailTarget = DetailTarget.Artist(t.artist)
                                activeTab = BeatsRootTab.Library
                            },
                            onRemoveFromPlaylist = currentPlaylistId?.let { pid ->
                                {
                                    runCatching { BeatsCoreHolder.core.removeTrackFromPlaylist(pid, t.id) }
                                    BeatsCoreHolder.refreshLibrary()
                                }
                            },
                        )
                    }

                    // Pill-styled Toast Snackbar matching `.studio-toast`
                    SnackbarHost(
                        hostState = snackbarHostState,
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(bottom = 132.dp, start = 20.dp, end = 20.dp),
                    ) { data ->
                        Snackbar(
                            snackbarData = data,
                            containerColor = BeatsColors.Chalk,
                            contentColor = BeatsColors.VoidBlack,
                            shape = androidx.compose.foundation.shape.RoundedCornerShape(999.dp),
                        )
                    }
                }
            }
        }
    }

    override fun onStop() {
        super.onStop()
        if (BeatsCoreHolder.isReady) {
            runCatching { BeatsCoreHolder.core.saveSession() }
        }
    }

    private fun requestRuntimePermissions() {
        val perms = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            perms.add(Manifest.permission.READ_MEDIA_AUDIO)
            perms.add(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            perms.add(Manifest.permission.READ_EXTERNAL_STORAGE)
        }
        permissionLauncher.launch(perms.toTypedArray())
    }

    private fun resolveTreeUriToPath(treeUri: Uri): String? {
        val docId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return null
        val split = docId.split(":", limit = 2)
        if (split.size != 2) return null
        val type = split[0]
        val rel = split[1]
        return if (type.equals("primary", ignoreCase = true)) {
            val root = Environment.getExternalStorageDirectory().absolutePath
            if (rel.isEmpty()) root else "$root/$rel"
        } else {
            "/storage/$type/$rel"
        }
    }
}
