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
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.core.InitState
import com.greendiary.beats.core.LibraryRepository
import com.greendiary.beats.service.BeatsPlaybackService
import com.greendiary.beats.ui.components.AmbientObsidianSurface
import com.greendiary.beats.ui.components.BeatsBottomNav
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.BeatsRootTab
import com.greendiary.beats.ui.components.BeatsToastBanner
import com.greendiary.beats.ui.components.LocalBottomChromePadding
import com.greendiary.beats.ui.components.MiniPlayerBar
import com.greendiary.beats.ui.components.TrackActionSheet
import com.greendiary.beats.ui.screens.DetailTarget
import com.greendiary.beats.ui.screens.HomeScreen
import com.greendiary.beats.ui.screens.LibraryScreen
import com.greendiary.beats.ui.screens.LibrarySubTab
import com.greendiary.beats.ui.screens.NowPlayingSheet
import com.greendiary.beats.ui.screens.QueueSheet
import com.greendiary.beats.ui.screens.SearchScreen
import com.greendiary.beats.ui.screens.SettingsScreen
import com.greendiary.beats.ui.theme.BeatsColors
import com.greendiary.beats.ui.theme.BeatsTheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiTrack

class MainActivity : ComponentActivity() {
    private var controllerFuture: ListenableFuture<MediaController>? = null

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { results ->
        if (BeatsCoreHolder.isReady && results.values.any { it }) {
            BeatsCoreHolder.clearMissingArtCache()
            BeatsCoreHolder.runCoreWrite("MainActivity") { core -> core.startRescan() }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        BeatsCoreHolder.ensureInitAsync(applicationContext)
        requestRuntimePermissionsIfNeeded()

        setContent {
            BeatsTheme {
                val initState by BeatsCoreHolder.initState.collectAsState()
                LaunchedEffect(initState) {
                    if (initState is InitState.Ready) {
                        bindMediaControllerIfReady()
                    }
                }
                when (val st = initState) {
                    is InitState.Loading -> {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .background(BeatsColors.Obsidian),
                            contentAlignment = Alignment.Center,
                        ) {
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                CircularProgressIndicator(color = BeatsColors.SignalGreen)
                                Spacer(Modifier.height(14.dp))
                                Text(
                                    text = stringResource(R.string.loading_beats),
                                    color = BeatsColors.Ash,
                                    fontSize = 14.sp,
                                )
                            }
                        }
                    }
                    is InitState.Failed -> NativeInitErrorScreen(
                        error = st.error,
                        onRetry = { BeatsCoreHolder.retryInitAsync(applicationContext) },
                    )
                    is InitState.Ready -> BeatsAppRoot()
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        BeatsCoreHolder.setUiVisible(true)
        bindMediaControllerIfReady()
    }

    private fun bindMediaControllerIfReady() {
        if (!BeatsCoreHolder.isReady || controllerFuture != null) return
        runCatching {
            val token = SessionToken(this, ComponentName(this, BeatsPlaybackService::class.java))
            val future = MediaController.Builder(this, token).buildAsync()
            future.addListener({ runCatching { future.get() } }, ContextCompat.getMainExecutor(this))
            controllerFuture = future
        }
    }

    override fun onStop() {
        BeatsCoreHolder.setUiVisible(false)
        controllerFuture?.let {
            MediaController.releaseFuture(it)
            controllerFuture = null
        }
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        if (BeatsCoreHolder.isReady) {
            BeatsCoreHolder.syncFromCore()
        }
    }

    override fun onPause() {
        super.onPause()
        if (BeatsCoreHolder.isReady) {
            BeatsCoreHolder.saveSessionAsync()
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

    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val pagerState = rememberPagerState(initialPage = 0, pageCount = { BeatsRootTab.entries.size })
    val tabScope = rememberCoroutineScope()
    var navJob by remember { mutableStateOf<Job?>(null) }
    var intendedTab by remember { mutableStateOf(BeatsRootTab.Home) }
    var isProgrammaticNav by remember { mutableStateOf(false) }
    val activeTab = BeatsRootTab.entries[pagerState.currentPage]
    val navigateToTab: (BeatsRootTab) -> Unit = { target ->
        val leavingSearch = pagerState.currentPage == BeatsRootTab.Search.ordinal && target != BeatsRootTab.Search
        intendedTab = target
        isProgrammaticNav = true
        if (target != BeatsRootTab.Search) {
            focusManager.clearFocus(force = true)
            keyboardController?.hide()
        }
        navJob?.cancel()
        navJob = tabScope.launch {
            try {
                if (leavingSearch) {
                    // Let Compose commit focus clearance on Search's BasicTextField before scrolling
                    // so IME inset collapse / BringIntoView cannot yank HorizontalPager back to Search.
                    withFrameNanos {}
                }
                try {
                    pagerState.animateScrollToPage(
                        page = target.ordinal,
                        animationSpec = spring(
                            dampingRatio = Spring.DampingRatioNoBouncy,
                            stiffness = Spring.StiffnessMediumLow,
                        ),
                    )
                } catch (e: CancellationException) {
                    if (intendedTab != target) throw e
                }
                if (intendedTab == target && pagerState.currentPage != target.ordinal) {
                    pagerState.scrollToPage(target.ordinal)
                }
            } finally {
                if (intendedTab == target) {
                    isProgrammaticNav = false
                }
            }
        }
    }
    LaunchedEffect(pagerState.settledPage, pagerState.isScrollInProgress, isProgrammaticNav) {
        if (!pagerState.isScrollInProgress && !isProgrammaticNav) {
            intendedTab = BeatsRootTab.entries[pagerState.settledPage]
        }
    }
    var libraryInitialSubTab by remember { mutableStateOf(LibrarySubTab.Songs) }
    var librarySubTabTrigger by remember { mutableIntStateOf(0) }
    var detailTarget by remember { mutableStateOf<DetailTarget?>(null) }
    var showNowPlaying by remember { mutableStateOf(false) }
    var showQueue by remember { mutableStateOf(false) }
    var actionTrack by remember { mutableStateOf<FfiTrack?>(null) }
    var toastMsg by remember { mutableStateOf<String?>(null) }
    var toastId by remember { mutableLongStateOf(0L) }

    val playlists by produceState(initialValue = emptyList(), libVer) { value = LibraryRepository.listPlaylists() }

    LaunchedEffect(Unit) {
        BeatsCoreHolder.toast.collect { msg ->
            toastMsg = msg
            toastId += 1L
        }
    }
    LaunchedEffect(toastId) {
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
                BeatsCoreHolder.runCoreWrite("Folder", afterWrite = { BeatsCoreHolder.refreshLibrary() }) { core ->
                    core.addFolder(resolved)
                }
                BeatsCoreHolder.showToast("Scanning $resolved...")
            } else {
                BeatsCoreHolder.showToast("Please pick a folder inside internal storage or SD card.")
            }
        }
    }

    LaunchedEffect(pagerState.currentPage, showNowPlaying, showQueue) {
        if (BeatsRootTab.entries[pagerState.currentPage] != BeatsRootTab.Search || showNowPlaying || showQueue) {
            focusManager.clearFocus(force = true)
            keyboardController?.hide()
        }
    }

    BackHandler(
        enabled = showNowPlaying || showQueue || (activeTab == BeatsRootTab.Library && detailTarget != null),
    ) {
        when {
            showQueue -> showQueue = false
            showNowPlaying -> showNowPlaying = false
            activeTab == BeatsRootTab.Library && detailTarget != null -> detailTarget = null
        }
    }

    val density = LocalDensity.current
    var bottomChromeHeightPx by remember { mutableIntStateOf(0) }
    val bottomChromePadding = with(density) { bottomChromeHeightPx.toDp() }

    CompositionLocalProvider(LocalBottomChromePadding provides bottomChromePadding) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(BeatsColors.VoidBlack),
        ) {
            // Main full-bleed borderless Obsidian + Ambient surface extending edge-to-edge
            // behind the transparent bottom navigation bar
            AmbientObsidianSurface(
                ambientColor = ambientColor,
                modifier = Modifier.fillMaxSize(),
            ) {
                HorizontalPager(
                    state = pagerState,
                    beyondViewportPageCount = 1,
                    modifier = Modifier.fillMaxSize(),
                ) { page ->
                    when (BeatsRootTab.entries[page]) {
                        BeatsRootTab.Home -> HomeScreen(
                            onOpenDetail = { target ->
                                detailTarget = target
                                navigateToTab(BeatsRootTab.Library)
                            },
                            onSeeAllSongs = {
                                detailTarget = null
                                libraryInitialSubTab = LibrarySubTab.Songs
                                librarySubTabTrigger += 1
                                navigateToTab(BeatsRootTab.Library)
                            },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Library -> LibraryScreen(
                            detailTarget = detailTarget,
                            initialSubTab = libraryInitialSubTab,
                            subTabTrigger = librarySubTabTrigger,
                            onOpenDetail = { detailTarget = it },
                            onCloseDetail = { detailTarget = null },
                            onPickFolder = { folderPicker.launch(null) },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Search -> SearchScreen(
                            isActive = intendedTab == BeatsRootTab.Search &&
                                pagerState.settledPage == BeatsRootTab.Search.ordinal &&
                                pagerState.targetPage == BeatsRootTab.Search.ordinal &&
                                !showNowPlaying && !showQueue,
                            onOpenDetail = { target ->
                                detailTarget = target
                                navigateToTab(BeatsRootTab.Library)
                            },
                            onTrackMore = { actionTrack = it },
                        )

                        BeatsRootTab.Settings -> SettingsScreen(
                            onPickFolder = { folderPicker.launch(null) },
                            onShowToast = { BeatsCoreHolder.showToast(it) },
                        )
                    }
                }
            }

            // Overlaid bottom chrome: full-width Mini-Player docked directly above the
            // translucent Liquid Glass Bottom Nav so scrolling content peeks through below
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .onSizeChanged { bottomChromeHeightPx = it.height },
            ) {
                if (snapshot.currentTrack != null) {
                    MiniPlayerBar(
                        snapshot = snapshot,
                        positionSec = positionSec,
                        ambientColor = ambientColor,
                        onOpenNowPlaying = { showNowPlaying = true },
                        onTogglePlay = { BeatsCoreHolder.togglePlayPause() },
                        onToggleFavorite = { id ->
                            BeatsCoreHolder.runCoreWrite("Favorite", afterWrite = { BeatsCoreHolder.refreshLibrary() }) { core ->
                                core.toggleFavorite(id)
                            }
                        },
                    )
                }

                BeatsBottomNav(
                    activeTab = activeTab,
                    pageOffset = pagerState.currentPage + pagerState.currentPageOffsetFraction,
                    hasMiniPlayer = snapshot.currentTrack != null,
                    onSelectTab = { tab ->
                        if (tab == BeatsRootTab.Library && activeTab == BeatsRootTab.Library) {
                            detailTarget = null
                        }
                        navigateToTab(tab)
                    },
                )
            }

            // Full-screen Now Playing overlay (with integrated Lyrics stage)
            if (showNowPlaying) {
                NowPlayingSheet(
                    onDismiss = { showNowPlaying = false },
                    onOpenQueue = { showQueue = true },
                )
            }

            // Screen-aware, zero-overlap floating toast banner
            BeatsToastBanner(
                message = toastMsg,
                isNowPlayingOpen = showNowPlaying,
                hasMiniPlayer = snapshot.currentTrack != null,
                modifier = Modifier.align(Alignment.BottomCenter),
            )
        }
    }

    if (showQueue) {
        QueueSheet(onDismiss = { showQueue = false })
    }

    val trackForSheet = actionTrack
    if (trackForSheet != null) {
        val currentPlId = (detailTarget as? DetailTarget.Playlist)?.playlistId
        TrackActionSheet(
            track = trackForSheet,
            playlists = playlists,
            currentPlaylistId = currentPlId,
            onDismiss = { actionTrack = null },
            onPlayNext = { BeatsCoreHolder.runCoreWrite("Queue") { core -> core.playNext(trackForSheet.id) } },
            onEnqueue = { BeatsCoreHolder.runCoreWrite("Queue") { core -> core.enqueueTrack(trackForSheet.id) } },
            onToggleFavorite = {
                BeatsCoreHolder.runCoreWrite("Favorite", afterWrite = { BeatsCoreHolder.refreshLibrary() }) { core ->
                    core.toggleFavorite(trackForSheet.id)
                }
            },
            onAddToPlaylist = { pid ->
                BeatsCoreHolder.runCoreWrite(
                    "Playlist",
                    afterWrite = {
                        BeatsCoreHolder.refreshLibrary()
                        BeatsCoreHolder.showToast("Added to playlist")
                    },
                ) { core ->
                    core.addTrackToPlaylist(pid, trackForSheet.id)
                }
            },
            onGoToAlbum = {
                detailTarget = DetailTarget.Album(trackForSheet.album, trackForSheet.albumArtist)
                navigateToTab(BeatsRootTab.Library)
            },
            onGoToArtist = {
                detailTarget = DetailTarget.Artist(trackForSheet.artist)
                navigateToTab(BeatsRootTab.Library)
            },
            onRemoveFromPlaylist = currentPlId?.let { pid ->
                {
                    BeatsCoreHolder.runCoreWrite(
                        "Playlist",
                        afterWrite = {
                            BeatsCoreHolder.refreshLibrary()
                            BeatsCoreHolder.showToast("Removed from playlist")
                        },
                    ) { core ->
                        core.removeTrackFromPlaylist(pid, trackForSheet.id)
                    }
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
private fun NativeInitErrorScreen(error: String, onRetry: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.VoidBlack)
            .padding(24.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        Spacer(Modifier.height(32.dp))
        Text(
            text = stringResource(R.string.init_error_title),
            color = BeatsColors.MutedRose,
            fontSize = 18.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(Modifier.height(10.dp))
        Text(text = error, color = BeatsColors.Ash, fontSize = 12.sp)
        Spacer(Modifier.height(18.dp))
        BeatsPill(
            label = stringResource(R.string.action_retry),
            selected = true,
            onClick = onRetry,
        )
    }
}
