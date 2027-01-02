package com.greendiary.beats.core

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import java.util.concurrent.atomic.AtomicBoolean
import androidx.compose.ui.graphics.Color
import androidx.core.content.ContextCompat
import com.greendiary.beats.service.BeatsPlaybackService
import kotlin.math.PI
import kotlin.math.cos
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.withContext
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.BeatsCoreHandle
import uniffi.beats_android_ffi.BeatsEventListener
import uniffi.beats_android_ffi.FfiAudioSettings
import uniffi.beats_android_ffi.FfiEqState
import uniffi.beats_android_ffi.FfiLibraryStats
import uniffi.beats_android_ffi.FfiLyrics
import uniffi.beats_android_ffi.FfiPlaybackSnapshot
import uniffi.beats_android_ffi.FfiRepeatMode
import uniffi.beats_android_ffi.FfiSleepMode
import uniffi.beats_android_ffi.FfiTrack

data class ScanProgressState(
    val running: Boolean = false,
    val scanned: Int = 0,
    val total: Int = 0,
)

sealed interface InitState {
    data object Loading : InitState
    data object Ready : InitState
    data class Failed(val error: String) : InitState
}

object BeatsCoreHolder {
    private val DefaultAmbientColor = Color(0xFF702256)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    @OptIn(ExperimentalCoroutinesApi::class)
    private val coreWriteDispatcher = Dispatchers.IO.limitedParallelism(1)
    private val coreWriteScope = CoroutineScope(SupervisorJob() + coreWriteDispatcher)

    private val _initState = MutableStateFlow<InitState>(InitState.Loading)
    val initState: StateFlow<InitState> = _initState.asStateFlow()

    @Volatile
    var isReady = false
        private set

    @Volatile
    var initError: String? = null
        private set

    private var initialized: Boolean
        get() = isReady
        set(v) { isReady = v }

    private val initLock = Any()
    @Volatile
    private var initStarted = false

    private lateinit var appContext: Context
    private lateinit var audioManager: AudioManager
    private val wakeLockLock = Any()
    private var wakeLock: PowerManager.WakeLock? = null
    private var wakeLockAcquiredAtMs: Long = 0L
    private enum class PendingTransportCmd { PLAY, PAUSE, TOGGLE_PLAY_PAUSE, NEXT, PREV }

    private val pendingTransportLock = Any()
    private val pendingTransportCmds = ArrayDeque<PendingTransportCmd>()
    private val uiVisible = AtomicBoolean(true)

    private fun enqueuePendingTransport(cmd: PendingTransportCmd) {
        synchronized(pendingTransportLock) {
            if (pendingTransportCmds.size >= 8) pendingTransportCmds.removeFirst()
            pendingTransportCmds.addLast(cmd)
        }
        BeatsDiagnostics.record("INFO", "Transport", "Queued $cmd until core is ready")
    }

    private fun drainPendingTransportCmds() {
        val cmds = synchronized(pendingTransportLock) {
            val copy = pendingTransportCmds.toList()
            pendingTransportCmds.clear()
            copy
        }
        for (cmd in cmds) {
            when (cmd) {
                PendingTransportCmd.PLAY -> play()
                PendingTransportCmd.PAUSE -> pause()
                PendingTransportCmd.TOGGLE_PLAY_PAUSE -> togglePlayPause()
                PendingTransportCmd.NEXT -> nextTrack()
                PendingTransportCmd.PREV -> prevTrack()
            }
        }
    }

    fun setUiVisible(visible: Boolean) {
        uiVisible.set(visible)
    }

    fun retryInitAsync(context: Context) {
        synchronized(initLock) {
            if (initialized) return
            initStarted = false
        }
        ensureInitAsync(context)
    }
    private var focusRequest: AudioFocusRequest? = null

    private val focusMachine = AudioFocusStateMachine()
    private val sleepTimer = SleepTimerController { SystemClock.elapsedRealtime() }

    @Volatile
    private var lastSeekUptimeMs = 0L

    lateinit var core: BeatsCoreHandle
        private set

    private val _playback = MutableStateFlow(
        FfiPlaybackSnapshot(
            isPlaying = false,
            positionSec = 0.0,
            durationSec = 0.0,
            shuffle = false,
            repeat = FfiRepeatMode.OFF,
            sleepMode = FfiSleepMode.Off,
            sleepRemainingSec = null,
            currentTrack = null,
            queueIndex = null,
            queueLen = 0u,
        )
    )
    val playback: StateFlow<FfiPlaybackSnapshot> = _playback.asStateFlow()

    private val _positionSec = MutableStateFlow(0.0)
    val positionSec: StateFlow<Double> = _positionSec.asStateFlow()

    val sleepRemainingSec: StateFlow<Long?> = sleepTimer.remainingSec

    private val _queue = MutableStateFlow<List<FfiTrack>>(emptyList())
    val queue: StateFlow<List<FfiTrack>> = _queue.asStateFlow()

    private val _queueIndex = MutableStateFlow<Int?>(null)
    val queueIndex: StateFlow<Int?> = _queueIndex.asStateFlow()

    private val _lyrics = MutableStateFlow<FfiLyrics?>(null)
    val lyrics: StateFlow<FfiLyrics?> = _lyrics.asStateFlow()

    private val _lyricsLoading = MutableStateFlow(false)
    val lyricsLoading: StateFlow<Boolean> = _lyricsLoading.asStateFlow()

    private val _offlineLyricsOnly = MutableStateFlow(false)
    val offlineLyricsOnly: StateFlow<Boolean> = _offlineLyricsOnly.asStateFlow()

    private const val PREFS_PRIVACY = "beats_privacy_prefs"
    private const val KEY_OFFLINE_LYRICS = "offline_lyrics_only"

    fun setOfflineLyricsOnly(offline: Boolean) {
        _offlineLyricsOnly.value = offline
        if (::appContext.isInitialized) {
            appContext.getSharedPreferences(PREFS_PRIVACY, Context.MODE_PRIVATE)
                .edit()
                .putBoolean(KEY_OFFLINE_LYRICS, offline)
                .apply()
        }
        BeatsDiagnostics.record("INFO", "Privacy", "offlineLyricsOnly=$offline")
    }

    private val _scanProgress = MutableStateFlow(ScanProgressState())
    val scanProgress: StateFlow<ScanProgressState> = _scanProgress.asStateFlow()

    private val _eqState = MutableStateFlow<FfiEqState?>(null)
    val eqState: StateFlow<FfiEqState?> = _eqState.asStateFlow()

    private val _audioSettings = MutableStateFlow<FfiAudioSettings?>(null)
    val audioSettings: StateFlow<FfiAudioSettings?> = _audioSettings.asStateFlow()

    private val _libraryStats = MutableStateFlow<FfiLibraryStats?>(null)
    val libraryStats: StateFlow<FfiLibraryStats?> = _libraryStats.asStateFlow()

    private val _libraryVersion = MutableStateFlow(0L)
    val libraryVersion: StateFlow<Long> = _libraryVersion.asStateFlow()

    private val _artVersion = MutableStateFlow(0L)
    val artVersion: StateFlow<Long> = _artVersion.asStateFlow()

    private val _ambientColor = MutableStateFlow(DefaultAmbientColor)
    val ambientColor: StateFlow<Color> = _ambientColor.asStateFlow()

    private val _toast = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val toast: SharedFlow<String> = _toast.asSharedFlow()

    private val artworkRepo = ArtworkRepository(
        scope = scope,
        getCoverArtBytes = { id -> if (initialized) core.getCoverArtBytes(id) else null },
        getTrackPath = { id -> if (initialized) core.getTrackPath(id) else null },
        onArtUpdated = { _artVersion.value = _artVersion.value + 1L },
    )

    @Volatile
    private var lastLoadedTrackId: Long? = null

    @Volatile
    private var lastNotifiedPlaying: Boolean = false

    @Volatile
    private var lastPrefetchRepeat: FfiRepeatMode? = null

    @Volatile
    private var sleepFadeJob: Job? = null

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        if (!initialized) return@OnAudioFocusChangeListener
        val event = when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> FocusEvent.LOSS
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> FocusEvent.LOSS_TRANSIENT
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> FocusEvent.LOSS_TRANSIENT_CAN_DUCK
            AudioManager.AUDIOFOCUS_GAIN -> FocusEvent.GAIN
            else -> return@OnAudioFocusChangeListener
        }
        val reaction = focusMachine.onFocusChange(event, _playback.value.isPlaying)
        reaction.ducking?.let { core.setAudioDucking(it) }
        if (reaction.pause) core.pause()
        if (reaction.play) {
            cancelSleepFadeAndRestoreVolume()
            core.play()
            // Re-sync notification once Rust emits playing=true (covers OEM Telecom/call release lag)
            scope.launch {
                delay(120L)
                if (initialized && _playback.value.isPlaying) {
                    BeatsPlaybackService.ensureNotificationActive(appContext, isPlaying = true)
                }
            }
        }
        reaction.wakeLock?.let { updateWakeLock(it) }
    }

    private fun handleOutputDisconnected() {
        val action = focusMachine.onOutputDisconnected(SystemClock.elapsedRealtime())
        if (action.pause) core.pause()
        action.wakeLock?.let { updateWakeLock(it) }
        if (action.reopenOutput) core.reopenOutput()
    }

    private val noisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && initialized) {
                handleOutputDisconnected()
            }
        }
    }

    @Volatile
    private var routeReopenJob: Job? = null

    private val audioDeviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>?) {
            if (!initialized || addedDevices.isNullOrEmpty()) return
            val hasOutput = addedDevices.any { it.isSink }
            if (hasOutput && _playback.value.isPlaying) {
                routeReopenJob?.cancel()
                routeReopenJob = scope.launch {
                    delay(200)
                    if (initialized && _playback.value.isPlaying) {
                        core.reopenOutput()
                    }
                }
            }
        }

        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>?) {
            if (!initialized || removedDevices.isNullOrEmpty()) return
            val removedExternal = removedDevices.any { info ->
                info.isSink && info.type in setOf(
                    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
                    AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
                    AudioDeviceInfo.TYPE_WIRED_HEADSET,
                    AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
                    AudioDeviceInfo.TYPE_USB_HEADSET,
                    AudioDeviceInfo.TYPE_USB_DEVICE,
                    AudioDeviceInfo.TYPE_BLE_HEADSET,
                )
            }
            if (removedExternal && _playback.value.isPlaying) {
                handleOutputDisconnected()
            }
        }
    }

    /**
     * Non-blocking startup entry point: loads native libraries, opens WAL SQLite,
     * and restores the previous playback session on `Dispatchers.IO`.
     */
    fun ensureInitAsync(context: Context) {
        if (initialized) return
        val appCtx = context.applicationContext
        synchronized(initLock) {
            if (initialized || initStarted) return
            initStarted = true
            _initState.value = InitState.Loading
        }
        scope.launch {
            BeatsDiagnostics.installCrashRecorder(appCtx)
        scope.launch(Dispatchers.IO) {
            UpdateChecker.cleanupStaleUpdates(appCtx)
            BeatsDiagnostics.cleanupStaleExports(appCtx)
        }
            _offlineLyricsOnly.value = appCtx.getSharedPreferences(PREFS_PRIVACY, Context.MODE_PRIVATE)
                .getBoolean(KEY_OFFLINE_LYRICS, false)
            ensureInit(appCtx)
        }
    }

    fun ensureInit(context: Context) {
        synchronized(initLock) {
            if (initialized) return
            initStarted = true
            appContext = context.applicationContext
            audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager
            val pm = appContext.getSystemService(Context.POWER_SERVICE) as PowerManager
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Beats:AudioPlayback").apply {
                setReferenceCounted(false)
            }

            val listener = object : BeatsEventListener {
                override fun onPlaybackChanged(snapshot: FfiPlaybackSnapshot) {
                    _playback.value = snapshot
                    if (SystemClock.elapsedRealtime() - lastSeekUptimeMs > 180L) {
                        _positionSec.value = snapshot.positionSec
                    }
                    if (snapshot.sleepMode == FfiSleepMode.Off && sleepTimer.isActiveTimer) {
                        sleepTimer.cancel()
                    }
                    updateWakeLock(snapshot.isPlaying)
                    val wasPlaying = lastNotifiedPlaying
                    lastNotifiedPlaying = snapshot.isPlaying
                    if (snapshot.isPlaying && !wasPlaying) {
                        BeatsPlaybackService.ensureNotificationActive(appContext, isPlaying = true)
                    }

                    if (initialized && snapshot.repeat != lastPrefetchRepeat) {
                        lastPrefetchRepeat = snapshot.repeat
                        prefetchAdjacentArtwork()
                    }
                    val track = snapshot.currentTrack
                    val tid = track?.id
                    if (initialized && tid != lastLoadedTrackId) {
                        lastLoadedTrackId = tid
                        saveSessionAsync()
                        if (tid != null) {
                            _lyricsLoading.value = false
                            loadTrackSidecars(track)
                            prefetchAdjacentArtwork()
                        } else {
                            _lyrics.value = null
                            _lyricsLoading.value = false
                            _ambientColor.value = DefaultAmbientColor
                        }
                    }
                }

                override fun onQueueChanged(queue: List<FfiTrack>, currentIndex: UInt?) {
                    _queue.value = queue
                    _queueIndex.value = currentIndex?.toInt()
                    if (initialized) {
                        prefetchAdjacentArtwork()
                    }
                }

                override fun onLyricsLoaded(trackId: Long, lyrics: FfiLyrics?) {
                    if (_playback.value.currentTrack?.id == trackId) {
                        _lyricsLoading.value = false
                        if (lyrics != null) {
                            _lyrics.value = lyrics
                        }
                    }
                }

                override fun onScanProgress(scanned: UInt, total: UInt, finished: Boolean) {
                    _scanProgress.value = ScanProgressState(
                        running = !finished,
                        scanned = scanned.toInt(),
                        total = total.toInt(),
                    )
                    if (finished) {
                        clearMissingArtCache()
                        refreshLibrary()
                    }
                }

                override fun onToast(message: String) {
                    _toast.tryEmit(message)
                }

                override fun onAudioError(message: String) {
                    BeatsDiagnostics.record("ERROR", "Audio", message)
                    _toast.tryEmit("Audio error: $message")
                }
            }

            try {
                runCatching { System.loadLibrary("c++_shared") }
                core = BeatsCoreHandle(appContext.filesDir.absolutePath, listener)
                core.registerMediaDecoder(AndroidMediaCodecBridge())
                core.registerAudioOutput(
                    AndroidAudioTrackOutput(appContext) { frames ->
                        core.pullOutputPcmI16(frames)
                    }
                )
                initError = null
            } catch (t: Throwable) {
                val err = t.stackTraceToString()
                initError = err
                _initState.value = InitState.Failed(err)
                return
            }

            runCatching {
                ContextCompat.registerReceiver(
                    appContext,
                    noisyReceiver,
                    IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                    ContextCompat.RECEIVER_NOT_EXPORTED,
                )
            }
            runCatching {
                audioManager.registerAudioDeviceCallback(audioDeviceCallback, Handler(Looper.getMainLooper()))
            }

            // Populate initial snapshots and restore previous session BEFORE marking `initialized = true`
            // so early transport taps stay queued in `pendingTransportCmds` and are never overwritten.
            _eqState.value = core.getEqState()
            _audioSettings.value = core.getAudioSettings()
            _libraryStats.value = core.getLibraryStats()
            _libraryVersion.value = _libraryVersion.value + 1L
            core.restoreSession()
            val snap = core.getSnapshot()
            _playback.value = snap
            _positionSec.value = snap.positionSec
            _queue.value = core.getQueue()
            _queueIndex.value = snap.queueIndex?.toInt()
            initialized = true
            _initState.value = InitState.Ready
            snap.currentTrack?.let { restoredTrack ->
                lastLoadedTrackId = restoredTrack.id
                loadTrackSidecars(restoredTrack)
            }
            prefetchAdjacentArtwork()
            drainPendingTransportCmds()

            // Lifecycle-aware position poller: 100 ms while UI is visible & playing,
            // 500 ms while UI is visible & paused, and 1000 ms when backgrounded.
            scope.launch {
                while (isActive) {
                    val visible = uiVisible.get()
                    val playing = _playback.value.isPlaying
                    if (playing && SystemClock.elapsedRealtime() - lastSeekUptimeMs > 180L) {
                        _positionSec.value = core.getPositionSec()
                    }
                    val intervalMs = when {
                        visible && playing -> 100L
                        visible -> 500L
                        else -> 1000L
                    }
                    delay(intervalMs)
                }
            }

            // Single authoritative Doze-proof 1 Hz sleep timer, wake-lock renewal & 10s session checkpoint loop
            scope.launch {
                var checkpointTicks = 0
                while (isActive) {
                    if (sleepTimer.tick()) {
                        core.setSleepTimer(FfiSleepMode.Off)
                        triggerSmoothSleepTimerPause()
                    }
                    maybeRenewWakeLock()
                    if (_playback.value.isPlaying) {
                        checkpointTicks++
                        if (checkpointTicks >= 10) {
                            checkpointTicks = 0
                            saveSessionAsync()
                        }
                    } else {
                        checkpointTicks = 0
                    }
                    delay(1000)
                }
            }
        }
    }

    private fun loadTrackSidecars(track: FfiTrack) {
        if (!initialized) return
        val tid = track.id
        scope.launch {
            var localLyrics = runCatching { core.getLyricsLocal(tid) }.getOrNull()
            if (localLyrics == null && track.path.isNotBlank()) {
                val safLrc = SafSidecarBridge.findSidecarLrcText(appContext, track.path)
                if (!safLrc.isNullOrBlank()) {
                    localLyrics = runCatching { core.parseLyricsText(safLrc) }.getOrNull()
                }
            }
            if (_playback.value.currentTrack?.id == tid) {
                _lyrics.value = localLyrics
                if (localLyrics == null && !_offlineLyricsOnly.value && _audioSettings.value?.autoFetchLyrics != false) {
                    _lyricsLoading.value = true
                    runCatching { core.fetchLyricsAsync(tid, false) }
                        .onFailure { _lyricsLoading.value = false }
                } else {
                    _lyricsLoading.value = false
                }
            }
            _ambientColor.value = artworkRepo.extractAmbientColor(appContext, tid, DefaultAmbientColor)
            _artVersion.value = _artVersion.value + 1L
        }
    }

    fun fetchLyricsManual(trackId: Long) {
        if (!initialized || _lyricsLoading.value) return
        if (_offlineLyricsOnly.value) {
            _toast.tryEmit("Offline-only lyrics mode is enabled")
            return
        }
        _lyricsLoading.value = true
        scope.launch {
            runCatching { core.fetchLyricsAsync(trackId, true) }
                .onFailure { err ->
                    _lyricsLoading.value = false
                    BeatsDiagnostics.recordError("Lyrics", "manual fetch failed", err)
                    _toast.tryEmit("Lyrics fetch failed")
                }
        }
    }

    fun buildDiagnosticsSummary(): Map<String, String> {
        val pb = _playback.value
        val map = linkedMapOf(
            "initialized" to initialized.toString(),
            "offline_lyrics_only" to _offlineLyricsOnly.value.toString(),
            "is_playing" to pb.isPlaying.toString(),
            "queue_length" to pb.queueLen.toString(),
            "shuffle" to pb.shuffle.toString(),
            "repeat" to pb.repeat.name.lowercase(),
        )
        pb.queueIndex?.let { map["queue_index"] = it.toString() }
        pb.currentTrack?.let { tr ->
            map["active_codec"] = tr.codec
            map["active_sample_rate_hz"] = tr.sampleRateHz.toString()
            map["active_bit_depth"] = tr.bitDepth.toString()
            map["active_channels"] = tr.channels.toString()
            map["active_bitrate_kbps"] = tr.bitrateKbps.toString()
            map["active_lossless"] = tr.lossless.toString()
        }
        _audioSettings.value?.let { cfg ->
            map["gapless"] = cfg.gapless.toString()
            map["mono"] = cfg.mono.toString()
            map["crossfade_sec"] = String.format(java.util.Locale.US, "%.1f", cfg.crossfadeSec)
            map["loudness_mode"] = cfg.loudnessMode.name.lowercase()
        }
        _eqState.value?.let { eq ->
            map["eq_enabled"] = eq.enabled.toString()
            map["eq_preset"] = eq.presetName
            map["eq_preamp_db"] = String.format(java.util.Locale.US, "%.1f", eq.preampDb)
            map["eq_bass_boost_pct"] = String.format(java.util.Locale.US, "%.0f", eq.bassBoostPct)
        }
        _libraryStats.value?.let { st ->
            map["library_tracks"] = st.totalTracks.toString()
            map["library_lossless_tracks"] = st.losslessCount.toString()
            map["library_albums"] = st.totalAlbums.toString()
            map["library_artists"] = st.totalArtists.toString()
            map["library_total_plays"] = st.totalPlays.toString()
        }
        if (initialized) {
            runCatching { core.getLastError() }.getOrNull()?.let { map["last_native_error"] = it }
        }
        return map
    }

    /**
     * Executes a native core / SQLite / settings write off the main thread on `Dispatchers.IO`,
     * recording any failure in [BeatsDiagnostics] and running [afterWrite] once complete.
     */
    fun runCoreWrite(
        tag: String,
        afterWrite: (() -> Unit)? = null,
        block: (BeatsCoreHandle) -> Unit,
    ) {
        if (!initialized) return
        coreWriteScope.launch {
            runCatching { block(core) }
                .onSuccess { afterWrite?.invoke() }
                .onFailure { err -> BeatsDiagnostics.recordError(tag, "core write failed", err) }
        }
    }

    /**
     * Enqueues a non-blocking playback session save on the serial FIFO write lane.
     * Paired with automatic checkpoints on track change, pause, and every 10 s while playing,
     * this eliminates UI-thread stalls on pause/close while bounding position loss on hard kill.
     */
    fun saveSessionAsync() {
        if (!initialized) return
        coreWriteScope.launch {
            runCatching { core.saveSession() }
                .onFailure { err -> BeatsDiagnostics.recordError("Session", "saveSession failed", err) }
        }
    }

    suspend fun exportBackupJson(): Result<String> = withContext(coreWriteDispatcher) {
        if (!initialized) return@withContext Result.failure(IllegalStateException("Core not initialized"))
        runCatching { BeatsBackupManager.exportFromCore(core, _offlineLyricsOnly.value) }
    }

    suspend fun importBackupJson(rawJson: String): Result<BackupRestoreSummary> = withContext(coreWriteDispatcher) {
        if (!initialized) return@withContext Result.failure(IllegalStateException("Core not initialized"))
        BeatsBackupManager.importIntoCore(core, rawJson) { offline ->
            setOfflineLyricsOnly(offline)
        }.onSuccess {
            refreshEqAndSettings()
            refreshLibrary()
        }
    }

    fun showToast(message: String) {
        if (message.isNotBlank()) {
            _toast.tryEmit(message)
        }
    }

    private fun updateWakeLock(playing: Boolean) {
        synchronized(wakeLockLock) {
            val wl = wakeLock ?: return
            runCatching {
                if (playing) {
                    if (!wl.isHeld) {
                        wl.acquire(4 * 60 * 60 * 1000L)
                        wakeLockAcquiredAtMs = SystemClock.elapsedRealtime()
                    }
                } else {
                    if (wl.isHeld) wl.release()
                    wakeLockAcquiredAtMs = 0L
                }
            }
        }
    }

    private fun maybeRenewWakeLock() {
        if (!_playback.value.isPlaying) return
        val now = SystemClock.elapsedRealtime()
        synchronized(wakeLockLock) {
            val wl = wakeLock ?: return
            if (wl.isHeld && wakeLockAcquiredAtMs > 0L && now - wakeLockAcquiredAtMs >= 3 * 60 * 60 * 1000L) {
                runCatching {
                    wl.acquire(4 * 60 * 60 * 1000L)
                    wakeLockAcquiredAtMs = now
                }
            }
        }
    }

    private fun requestFocusOutcome(): FocusRequestOutcome {
        if (!initialized) return FocusRequestOutcome.FAILED
        val req = focusRequest ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            .setAcceptsDelayedFocusGain(true)
            .setOnAudioFocusChangeListener(focusListener)
            .build()
            .also { focusRequest = it }
        return when (audioManager.requestAudioFocus(req)) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> FocusRequestOutcome.GRANTED
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> FocusRequestOutcome.DELAYED
            else -> FocusRequestOutcome.FAILED
        }
    }

    private fun abandonAudioFocus() {
        focusRequest?.let { req ->
            runCatching { audioManager.abandonAudioFocusRequest(req) }
        }
    }

    private fun cancelSleepFadeAndRestoreVolume() {
        sleepFadeJob?.cancel()
        sleepFadeJob = null
        if (initialized) {
            runCatching { core.setPlaybackVolume(1.0f) }
        }
    }

    private fun triggerSmoothSleepTimerPause() {
        if (!initialized) return
        if (!_playback.value.isPlaying) {
            _toast.tryEmit("Sleep timer finished")
            return
        }
        sleepFadeJob?.cancel()
        sleepFadeJob = scope.launch {
            try {
                // Smooth 2.4s cosine fade-out to digital zero before pausing or abandoning audio focus
                // so Android's AudioTrack buffer drains silently and OEM Dolby/AGC cannot spike on release.
                val steps = 40
                for (i in 1..steps) {
                    if (!initialized || !_playback.value.isPlaying) {
                        delay(80L)
                        if (initialized && !_playback.value.isPlaying) {
                            runCatching { core.setPlaybackVolume(1.0f) }
                        }
                        return@launch
                    }
                    val vol = (0.5 * (1.0 + cos(PI * i / steps))).toFloat().coerceIn(0f, 1f)
                    core.setPlaybackVolume(vol)
                    delay(60L)
                }
                core.setPlaybackVolume(0.0f)
                delay(180L)
                pause()
                delay(80L)
                if (initialized && !_playback.value.isPlaying) {
                    core.setPlaybackVolume(1.0f)
                }
                _toast.tryEmit("Sleep timer paused playback")
            } finally {
                if (sleepFadeJob === coroutineContext[Job]) {
                    sleepFadeJob = null
                }
            }
        }
    }

    fun play() {
        if (!initialized) {
            enqueuePendingTransport(PendingTransportCmd.PLAY)
            return
        }
        cancelSleepFadeAndRestoreVolume()
        val action = focusMachine.onPlay(requestFocusOutcome())
        if (action.executeCoreOp) {
            core.play()
            BeatsPlaybackService.ensureNotificationActive(appContext, isPlaying = true)
        }
        action.wakeLock?.let { updateWakeLock(it) }
        action.toast?.let { _toast.tryEmit(it) }
    }

    fun pause() {
        if (!initialized) {
            enqueuePendingTransport(PendingTransportCmd.PAUSE)
            return
        }
        val action = focusMachine.onPause()
        if (action.executeCoreOp) core.pause()
        action.wakeLock?.let { updateWakeLock(it) }
        if (action.abandonFocus) abandonAudioFocus()
        coreWriteScope.launch { runCatching { core.saveSession() } }
    }

    fun togglePlayPause() {
        if (!initialized) {
            enqueuePendingTransport(PendingTransportCmd.TOGGLE_PLAY_PAUSE)
            return
        }
        if (_playback.value.isPlaying) pause() else play()
    }

    fun syncFromCore() {
        if (!initialized) return
        scope.launch {
            val snap = core.getSnapshot()
            _playback.value = snap
            if (SystemClock.elapsedRealtime() - lastSeekUptimeMs > 180L) {
                _positionSec.value = snap.positionSec
            }
            _queue.value = core.getQueue()
            _queueIndex.value = snap.queueIndex?.toInt()
            prefetchAdjacentArtwork()
        }
    }

    fun nextTrack() {
        if (!initialized) {
            enqueuePendingTransport(PendingTransportCmd.NEXT)
            return
        }
        cancelSleepFadeAndRestoreVolume()
        val action = focusMachine.onSkipTrack(_playback.value.isPlaying) { requestFocusOutcome() }
        if (action.executeCoreOp) core.nextTrack()
        if (action.pauseAfterOp) core.pause()
        action.wakeLock?.let { updateWakeLock(it) }
        action.toast?.let { _toast.tryEmit(it) }
    }

    fun prevTrack() {
        if (!initialized) {
            enqueuePendingTransport(PendingTransportCmd.PREV)
            return
        }
        cancelSleepFadeAndRestoreVolume()
        val action = focusMachine.onSkipTrack(_playback.value.isPlaying) { requestFocusOutcome() }
        if (action.executeCoreOp) core.prevTrack()
        if (action.pauseAfterOp) core.pause()
        action.wakeLock?.let { updateWakeLock(it) }
        action.toast?.let { _toast.tryEmit(it) }
    }

    fun seekSec(sec: Double) {
        if (!initialized) return
        val maxDur = _playback.value.durationSec
        val clamped = if (maxDur > 0.0) sec.coerceIn(0.0, maxDur) else sec.coerceAtLeast(0.0)
        lastSeekUptimeMs = SystemClock.elapsedRealtime()
        _positionSec.value = clamped
        core.seekSec(clamped)
    }

    fun setSleepTimer(mode: FfiSleepMode) {
        if (!initialized) return
        cancelSleepFadeAndRestoreVolume()
        when (mode) {
            is FfiSleepMode.Minutes -> sleepTimer.setMinutes(mode.mins.toInt())
            else -> sleepTimer.cancel()
        }
        core.setSleepTimer(mode)
    }

    fun playTrackList(trackIds: List<Long>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (!initialized || trackIds.isEmpty()) return
        cancelSleepFadeAndRestoreVolume()
        val action = focusMachine.onPlayTrackList(requestFocusOutcome())
        if (action.executeCoreOp) {
            core.playTrackList(trackIds, startIndex.coerceAtLeast(0).toUInt(), shuffle)
        }
        if (action.pauseAfterOp) core.pause()
        action.wakeLock?.let { updateWakeLock(it) }
        action.toast?.let { _toast.tryEmit(it) }
    }

    fun registerSafFolder(fsPath: String, treeUri: Uri) {
        if (!initialized) return
        SafSidecarBridge.registerFolder(appContext, fsPath, treeUri)
        clearMissingArtCache()
        _artVersion.value = _artVersion.value + 1L
    }

    fun unregisterSafFolder(fsPath: String) {
        if (!initialized) return
        SafSidecarBridge.unregisterFolder(appContext, fsPath)
    }

    fun clearMissingArtCache() {
        artworkRepo.clearMissingCache()
        SafSidecarBridge.clearCache()
    }

    fun refreshEqAndSettings() {
        if (!initialized) return
        scope.launch {
            _eqState.value = core.getEqState()
            _audioSettings.value = core.getAudioSettings()
        }
    }

    fun refreshLibrary() {
        if (!initialized) return
        scope.launch {
            _libraryStats.value = core.getLibraryStats()
            _libraryVersion.value = _libraryVersion.value + 1L
        }
    }

    fun getCachedCoverBitmap(trackId: Long): Bitmap? {
        if (!initialized) return null
        return artworkRepo.getCachedBitmap(trackId)
    }

    private fun prefetchAdjacentArtwork() {
        if (!initialized) return
        val q = _queue.value
        val curId = _playback.value.currentTrack?.id
        val idx = _queueIndex.value ?: curId?.let { id -> q.indexOfFirst { it.id == id }.takeIf { it >= 0 } }
        val ids = ArrayList<Long>(3)
        if (idx != null && idx in q.indices) {
            ids.add(q[idx].id)
            if (q.size > 1) {
                val wrap = _playback.value.repeat == FfiRepeatMode.ALL
                val nextIdx = when {
                    idx + 1 < q.size -> idx + 1
                    wrap -> 0
                    else -> null
                }
                val prevIdx = when {
                    idx - 1 >= 0 -> idx - 1
                    wrap -> q.lastIndex
                    else -> null
                }
                nextIdx?.let { ids.add(q[it].id) }
                prevIdx?.let { ids.add(q[it].id) }
            }
        } else if (curId != null) {
            ids.add(curId)
        }
        if (ids.isNotEmpty()) {
            artworkRepo.prefetchNeighbors(appContext, ids)
        }
    }

    suspend fun loadCoverBitmap(trackId: Long): Bitmap? {
        if (!initialized) return null
        return artworkRepo.loadCoverBitmap(appContext, trackId)
    }

    fun getCoverBytesForNotification(trackId: Long): ByteArray? {
        if (!initialized) return null
        return artworkRepo.getCoverBytesForNotification(appContext, trackId)
    }
}
