package com.greendiary.beats

import android.Manifest
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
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
import com.greendiary.beats.ui.screens.NowPlayingSheet
import com.greendiary.beats.ui.screens.QueueSheet
import com.greendiary.beats.ui.screens.SearchScreen
import com.greendiary.beats.ui.screens.SettingsScreen
import com.greendiary.beats.ui.theme.BeatsColors
import com.greendiary.beats.ui.theme.BeatsTheme
import kotlinx.coroutines.delay
import uniffi.beats_android_ffi.FfiTrack

class MainActivity : ComponentActivity() {
    private var controllerFuture: ListenableFuture<MediaController>? = null

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { results ->
        if (BeatsCoreHolder.isReady && results.values.any { it }) {
            BeatsCoreHolder.clearMissingArtCache()
            BeatsCoreHolder.core.startRescan()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        BeatsCoreHolder.ensureInit(applicationContext)
        requestRuntimePermissionsIfNeeded()

        setContent {
            BeatsTheme {
                val initErr = BeatsCoreHolder.initError
                if (initErr != null) {
                    NativeInitErrorScreen(initErr)
                } else {
                    BeatsAppRoot()
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        // Bind Media3 MediaController so BeatsPlaybackService attaches cleanly for
        // system media notifications, lock-screen controls, and headset buttons.
        if (BeatsCoreHolder.isReady) {
            runCatching {
                val token = SessionToken(this, ComponentName(this, BeatsPlaybackService::class.java))
                val future = MediaController.Builder(this, token).buildAsync()
                future.addListener({ runCatching { future.get() } }, ContextCompat.getMainExecutor(this))
                controllerFuture = future
            }
        }
    }

    override fun onStop() {
        controllerFuture?.let {
            MediaController.releaseFuture(it)
            controllerFuture = null
        }
        super.onStop()
    }

    override fun onPause() {
        super.onPause()
        if (BeatsCoreHolder.isReady) {
            runCatching { BeatsCoreHolder.core.saveSession() }
        }
    }

    private fun requestRuntimePermissionsIfNeeded() {
        val perms = listOf(
            Manifest.permission.READ_MEDIA_AUDIO,
            Manifest.permission.READ_MEDIA_IMAGES,
            Manifest.permission.POST_NOTIFICATIONS,
        )
        val missing = perms.filter {
            ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
        }
        if (missing.isNotEmpty()) {
            permissionLauncher.launch(missing.toTypedArray())
        }
    }
}

@Composable
private fun BeatsAppRoot() {
    val context = LocalContext.current
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val positionSec by BeatsCoreHolder.positionSec.collectAsState()
    val ambientColor by BeatsCoreHolder.ambientColor.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()

    var activeTab by remember { mutableStateOf(BeatsRootTab.Home) }
    var libraryInitialSubTab by remember { mutableStateOf(LibrarySubTab.Songs) }
    var detailTarget by remember { mutableStateOf<DetailTarget?>(null) }
    var showNowPlaying by remember { mutableStateOf(false) }
    var showQueue by remember { mutableStateOf(false) }
    var showEq by remember { mutableStateOf(false) }
    var actionTrack by remember { mutableStateOf<FfiTrack?>(null) }
    var toastMsg by remember { mutableStateOf<String?>(null) }

    val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }

    LaunchedEffect(Unit) {
        BeatsCoreHolder.toast.collect { msg ->
            toastMsg = msg
        }
    }
    LaunchedEffect(toastMsg) {
        if (toastMsg != null) {
            delay(2600)
            toastMsg = null
        }
    }

    val folderPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocumentTree()
    ) { uri: Uri? ->
        if (uri != null) {
            runCatching {
                context.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                )
            }
            val resolved = resolveTreeUriToPath(uri)
            if (resolved != null) {
                BeatsCoreHolder.registerSafFolder(resolved, uri)
                runCatching { BeatsCoreHolder.core.addFolder(resolved) }
                BeatsCoreHolder.refreshLibrary()
                toastMsg = "Scanning $resolved..."
            } else {
                toastMsg = "Please pick a folder inside internal storage or SD card."
            }
        }
    }

    BackHandler(enabled = showNowPlaying || showQueue || showEq || detailTarget != null) {
        when {
            showEq -> showEq = false
            showQueue -> showQueue = false
            showNowPlaying -> showNowPlaying = false
            detailTarget != null -> detailTarget = null
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.VoidBlack),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Main full-bleed borderless Obsidian + Ambient surface
            Box(modifier = Modifier.weight(1f)) {
                AmbientObsidianSurface(ambientColor = ambientColor) {
                    when (activeTab) {
                        BeatsRootTab.Home -> HomeScreen(
                            onOpenDetail = { target ->
                                detailTarget = target
                                activeTab = BeatsRootTab.Library
                            },
                            onSeeAllSongs = {
                                detailTarget = null
                                libraryInitialSubTab = LibrarySubTab.Songs
                                activeTab = BeatsRootTab.Library
                            },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Library -> LibraryScreen(
                            detailTarget = detailTarget,
                            initialSubTab = libraryInitialSubTab,
                            onOpenDetail = { detailTarget = it },
                            onCloseDetail = { detailTarget = null },
                            onPickFolder = { folderPicker.launch(null) },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Search -> SearchScreen(
                            onOpenDetail = { target ->
                                detailTarget = target
                                activeTab = BeatsRootTab.Library
                            },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Settings -> SettingsScreen(
                            onPickFolder = { folderPicker.launch(null) },
                            onShowToast = { toastMsg = it },
                        )
                    }
                }
            }

            // Full-width borderless Mini-Player docked above Liquid Glass Bottom Nav
            if (snapshot.currentTrack != null) {
                MiniPlayerBar(
                    snapshot = snapshot,
                    positionSec = positionSec,
                    ambientColor = ambientColor,
                    onOpenNowPlaying = { showNowPlaying = true },
                    onTogglePlay = { BeatsCoreHolder.togglePlayPause() },
                    onToggleFavorite = { id ->
                        BeatsCoreHolder.core.toggleFavorite(id)
                        BeatsCoreHolder.refreshLibrary()
                    },
                )
            }

            // 4-destination Liquid Glass Bottom Nav
            BeatsBottomNav(
                activeTab = activeTab,
                onSelectTab = { tab ->
                    if (tab == BeatsRootTab.Library && activeTab == BeatsRootTab.Library) {
                        detailTarget = null
                    }
                    activeTab = tab
                },
            )
        }

        // Full-screen Now Playing overlay (with integrated Lyrics stage)
        if (showNowPlaying) {
            NowPlayingSheet(
                onDismiss = { showNowPlaying = false },
                onOpenQueue = { showQueue = true },
                onOpenEq = { showEq = true },
            )
        }

        // Floating toast banner
        val msg = toastMsg
        if (msg != null) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 128.dp, start = 20.dp, end = 20.dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(Color(0xEE181818))
                    .padding(horizontal = 16.dp, vertical = 9.dp),
            ) {
                Text(
                    text = msg,
                    color = BeatsColors.Chalk,
                    fontSize = 13.5.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
    }

    if (showQueue) {
        QueueSheet(onDismiss = { showQueue = false })
    }

    if (showEq) {
        EqualizerBottomSheet(onDismiss = { showEq = false })
    }

    val trackForSheet = actionTrack
    if (trackForSheet != null) {
        val currentPlId = (detailTarget as? DetailTarget.Playlist)?.playlistId
        TrackActionSheet(
            track = trackForSheet,
            playlists = playlists,
            currentPlaylistId = currentPlId,
            onDismiss = { actionTrack = null },
            onPlayNext = { BeatsCoreHolder.core.playNext(trackForSheet.id) },
            onEnqueue = { BeatsCoreHolder.core.enqueueTrack(trackForSheet.id) },
            onToggleFavorite = {
                BeatsCoreHolder.core.toggleFavorite(trackForSheet.id)
                BeatsCoreHolder.refreshLibrary()
            },
            onAddToPlaylist = { pid ->
                runCatching { BeatsCoreHolder.core.addTrackToPlaylist(pid, trackForSheet.id) }
                BeatsCoreHolder.refreshLibrary()
                toastMsg = "Added to playlist"
            },
            onGoToAlbum = {
                detailTarget = DetailTarget.Album(trackForSheet.album, trackForSheet.albumArtist)
                activeTab = BeatsRootTab.Library
            },
            onGoToArtist = {
                detailTarget = DetailTarget.Artist(trackForSheet.artist)
                activeTab = BeatsRootTab.Library
            },
            onRemoveFromPlaylist = currentPlId?.let { pid ->
                {
                    runCatching { BeatsCoreHolder.core.removeTrackFromPlaylist(pid, trackForSheet.id) }
                    BeatsCoreHolder.refreshLibrary()
                    toastMsg = "Removed from playlist"
                }
            },
        )
    }
}

private fun resolveTreeUriToPath(treeUri: Uri): String? {
    val docId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return null
    val parts = docId.split(":", limit = 2)
    val volume = parts.getOrNull(0) ?: return null
    val rel = parts.getOrNull(1).orEmpty().trimStart('/')
    val base = if (volume.equals("primary", ignoreCase = true)) {
        Environment.getExternalStorageDirectory().absolutePath
    } else {
        "/storage/$volume"
    }
    return if (rel.isEmpty()) base else "$base/$rel"
}

@Composable
private fun NativeInitErrorScreen(error: String) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.VoidBlack)
            .padding(20.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        Text(
            text = "Beats native audio core failed to initialize",
            color = BeatsColors.MutedRose,
            fontSize = 18.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(Modifier.height(10.dp))
        Text(text = error, color = BeatsColors.Ash, fontSize = 12.sp)
    }
}
