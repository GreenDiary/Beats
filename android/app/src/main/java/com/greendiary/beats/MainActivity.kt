package com.greendiary.beats

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.content.ClipData
import android.content.ClipboardManager
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.service.BeatsPlaybackService
import com.greendiary.beats.ui.components.MiniPlayerBar
import com.greendiary.beats.ui.components.TrackActionSheet
import com.greendiary.beats.ui.screens.DetailTarget
import com.greendiary.beats.ui.screens.DiscoverScreen
import com.greendiary.beats.ui.screens.EqualizerScreen
import com.greendiary.beats.ui.screens.LibraryScreen
import com.greendiary.beats.ui.screens.NowPlayingOverlay
import com.greendiary.beats.ui.screens.QueueSheet
import com.greendiary.beats.ui.screens.SettingsScreen
import com.greendiary.beats.ui.theme.BeatsColors
import com.greendiary.beats.ui.theme.BeatsTheme
import uniffi.beats_android_ffi.FfiTrack

private enum class RootTab(val label: String) {
    Library("Library"),
    Discover("Discover"),
    Eq("EQ"),
    Settings("Settings"),
}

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
        if (uri != null) {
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
        if (uri != null) {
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
        if (uri != null && pid != null) {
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
                            .background(BeatsColors.Canvas)
                            .verticalScroll(rememberScrollState())
                            .padding(20.dp),
                    ) {
                        Spacer(Modifier.height(36.dp))
                        Text("Beats Startup Diagnostic", color = BeatsColors.RoseCancel, fontSize = 20.sp)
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
                var activeTab by remember { mutableStateOf(RootTab.Library) }
                var detailTarget by remember { mutableStateOf<DetailTarget?>(null) }
                var showNowPlaying by remember { mutableStateOf(false) }
                var showQueue by remember { mutableStateOf(false) }
                var actionTrack by remember { mutableStateOf<FfiTrack?>(null) }

                val snapshot by BeatsCoreHolder.playback.collectAsState()
                val posSec by BeatsCoreHolder.positionSec.collectAsState()
                val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
                val snackbarHostState = remember { SnackbarHostState() }

                LaunchedEffect(Unit) {
                    BeatsCoreHolder.toast.collect { msg ->
                        snackbarHostState.showSnackbar(msg)
                    }
                }

                Box(modifier = Modifier.fillMaxSize().background(BeatsColors.Canvas)) {
                    Scaffold(
                        containerColor = BeatsColors.Canvas,
                        snackbarHost = { SnackbarHost(snackbarHostState) },
                        bottomBar = {
                            Column(modifier = Modifier.background(BeatsColors.Canvas)) {
                                MiniPlayerBar(
                                    snapshot = snapshot,
                                    positionSec = posSec,
                                    onOpenNowPlaying = { showNowPlaying = true },
                                    onTogglePlay = { BeatsCoreHolder.togglePlayPause() },
                                    onToggleFavorite = { BeatsCoreHolder.core.toggleFavorite(it) },
                                )
                                NavigationBar(containerColor = BeatsColors.Surface) {
                                    val items = listOf(
                                        Triple(RootTab.Library, Icons.Rounded.LibraryMusic, "Library"),
                                        Triple(RootTab.Discover, Icons.Rounded.Explore, "Discover"),
                                        Triple(RootTab.Eq, Icons.Rounded.Equalizer, "EQ"),
                                        Triple(RootTab.Settings, Icons.Rounded.Settings, "Settings"),
                                    )
                                    items.forEach { (tab, icon, label) ->
                                        NavigationBarItem(
                                            selected = activeTab == tab,
                                            onClick = {
                                                activeTab = tab
                                                if (tab != RootTab.Library) detailTarget = null
                                            },
                                            icon = { Icon(icon, contentDescription = label) },
                                            label = { Text(label) },
                                            colors = NavigationBarItemDefaults.colors(
                                                selectedIconColor = BeatsColors.Green,
                                                selectedTextColor = BeatsColors.Green,
                                                indicatorColor = BeatsColors.Green.copy(alpha = 0.14f),
                                                unselectedIconColor = BeatsColors.TextSecondary,
                                                unselectedTextColor = BeatsColors.TextSecondary,
                                            ),
                                        )
                                    }
                                }
                            }
                        },
                    ) { innerPadding ->
                        Box(modifier = Modifier.fillMaxSize().padding(innerPadding)) {
                            when (activeTab) {
                                RootTab.Library -> LibraryScreen(
                                    detailTarget = detailTarget,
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
                                RootTab.Discover -> DiscoverScreen(
                                    onOpenDetail = {
                                        detailTarget = it
                                        activeTab = RootTab.Library
                                    },
                                    onTrackMore = { actionTrack = it },
                                )
                                RootTab.Eq -> EqualizerScreen()
                                RootTab.Settings -> SettingsScreen(
                                    onPickFolder = { folderPickerLauncher.launch(null) }
                                )
                            }
                        }
                    }

                    if (showNowPlaying && snapshot.currentTrack != null) {
                        NowPlayingOverlay(
                            onClose = { showNowPlaying = false },
                            onOpenQueue = { showQueue = true },
                            onOpenEq = { activeTab = RootTab.Eq },
                        )
                    }

                    if (showQueue) {
                        QueueSheet(onDismiss = { showQueue = false })
                    }

                    actionTrack?.let { tr ->
                        val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }
                        TrackActionSheet(
                            track = tr,
                            playlists = playlists,
                            onDismiss = { actionTrack = null },
                            onPlayNext = { BeatsCoreHolder.core.playNext(tr.id) },
                            onAddToQueue = { BeatsCoreHolder.core.enqueueTrack(tr.id) },
                            onToggleFavorite = { BeatsCoreHolder.core.toggleFavorite(tr.id) },
                            onAddToPlaylist = { pid ->
                                runCatching { BeatsCoreHolder.core.addTrackToPlaylist(pid, tr.id) }
                                BeatsCoreHolder.refreshLibrary()
                            },
                        )
                    }
                }
            }
        }
    }

    override fun onStop() {
        super.onStop()
        if (BeatsCoreHolder.isReady) runCatching { BeatsCoreHolder.core.saveSession() }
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
        val docId = DocumentsContract.getTreeDocumentId(treeUri) ?: return null
        val parts = docId.split(":")
        val storageId = parts.firstOrNull() ?: return null
        val relPath = parts.getOrNull(1) ?: ""
        return if (storageId.equals("primary", ignoreCase = true)) {
            val base = Environment.getExternalStorageDirectory().absolutePath
            if (relPath.isEmpty()) base else "$base/$relPath"
        } else {
            if (relPath.isEmpty()) "/storage/$storageId" else "/storage/$storageId/$relPath"
        }
    }
}
