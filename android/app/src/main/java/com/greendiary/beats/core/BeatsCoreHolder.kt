package com.greendiary.beats.core

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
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
import android.util.LruCache
import androidx.compose.ui.graphics.Color
import androidx.core.content.ContextCompat
import androidx.palette.graphics.Palette
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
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
import kotlinx.coroutines.withContext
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
import java.io.ByteArrayOutputStream

data class ScanProgressState(
    val running: Boolean = false,
    val scanned: Int = 0,
    val total: Int = 0,
)

object BeatsCoreHolder {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    @Volatile
    var isReady = false
        private set

    @Volatile
    var initError: String? = null
        private set

    private var initialized: Boolean
        get() = isReady
        set(v) { isReady = v }
    private lateinit var appContext: Context
    private lateinit var audioManager: AudioManager
    private val wakeLockLock = Any()
    private var wakeLock: PowerManager.WakeLock? = null
    private var focusRequest: AudioFocusRequest? = null

    @Volatile
    private var resumeAfterFocusLoss = false

    @Volatile
    private var lastSeekUptimeMs = 0L

    @Volatile
    private var sleepDeadlineElapsedMs: Long? = null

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

    private val _sleepRemainingSec = MutableStateFlow<Long?>(null)
    val sleepRemainingSec: StateFlow<Long?> = _sleepRemainingSec.asStateFlow()

    private val _queue = MutableStateFlow<List<FfiTrack>>(emptyList())
    val queue: StateFlow<List<FfiTrack>> = _queue.asStateFlow()

    private val _queueIndex = MutableStateFlow<Int?>(null)
    val queueIndex: StateFlow<Int?> = _queueIndex.asStateFlow()

    private val _lyrics = MutableStateFlow<FfiLyrics?>(null)
    val lyrics: StateFlow<FfiLyrics?> = _lyrics.asStateFlow()

    private val _lyricsLoading = MutableStateFlow(false)
    val lyricsLoading: StateFlow<Boolean> = _lyricsLoading.asStateFlow()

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

    private val _ambientColor = MutableStateFlow(Color(0xFF702256))
    val ambientColor: StateFlow<Color> = _ambientColor.asStateFlow()

    private val _toast = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val toast: SharedFlow<String> = _toast.asSharedFlow()

    private val artCache = object : LruCache<Long, Bitmap>(24 * 1024) {
        override fun sizeOf(key: Long, value: Bitmap): Int = (value.byteCount / 1024).coerceAtLeast(1)
    }
    private val notifArtCache = object : LruCache<Long, ByteArray>(4 * 1024) {
        override fun sizeOf(key: Long, value: ByteArray): Int = (value.size / 1024).coerceAtLeast(1)
    }
    private val missingArt = HashSet<Long>()
    private val notifArtInFlight = HashSet<Long>()
    @Volatile
    private var lastLoadedTrackId: Long? = null

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        if (!initialized) return@OnAudioFocusChangeListener
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeAfterFocusLoss = false
                core.setAudioDucking(false)
                core.pause()
                updateWakeLock(false)
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                resumeAfterFocusLoss = _playback.value.isPlaying
                core.setAudioDucking(false)
                core.pause()
                updateWakeLock(false)
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                core.setAudioDucking(true)
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                core.setAudioDucking(false)
                if (resumeAfterFocusLoss) {
                    resumeAfterFocusLoss = false
                    core.play()
                    updateWakeLock(true)
                }
            }
        }
    }

    private val noisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && initialized) {
                resumeAfterFocusLoss = false
                core.pause()
                updateWakeLock(false)
                core.reopenOutput()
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
                resumeAfterFocusLoss = false
                core.pause()
                updateWakeLock(false)
                core.reopenOutput()
            }
        }
    }

    @Synchronized
    fun ensureInit(context: Context) {
        if (initialized) return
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
                if (snapshot.sleepMode == FfiSleepMode.Off) {
                    sleepDeadlineElapsedMs = null
                    _sleepRemainingSec.value = null
                }
                updateWakeLock(snapshot.isPlaying)

                val track = snapshot.currentTrack
                val tid = track?.id
                if (tid != lastLoadedTrackId) {
                    lastLoadedTrackId = tid
                    if (tid != null) {
                        _lyricsLoading.value = false
                        loadTrackSidecars(track)
                    } else {
                        _lyrics.value = null
                        _lyricsLoading.value = false
                        _ambientColor.value = Color(0xFF702256)
                    }
                }
            }

            override fun onQueueChanged(queue: List<FfiTrack>, currentIndex: UInt?) {
                _queue.value = queue
                _queueIndex.value = currentIndex?.toInt()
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
                _toast.tryEmit("Audio error: $message")
            }
        }

        try {
            runCatching { System.loadLibrary("c++_shared") }
            core = BeatsCoreHandle(appContext.filesDir.absolutePath, listener)
            initError = null
            initialized = true
        } catch (t: Throwable) {
            initError = t.stackTraceToString()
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

        refreshEqAndSettings()
        refreshLibrary()
        core.restoreSession()
        val snap = core.getSnapshot()
        _playback.value = snap
        _positionSec.value = snap.positionSec
        _queue.value = core.getQueue()
        _queueIndex.value = snap.queueIndex?.toInt()
        snap.currentTrack?.let { restoredTrack ->
            lastLoadedTrackId = restoredTrack.id
            loadTrackSidecars(restoredTrack)
        }

        // Smooth 100ms position ticker while playing (single atomic read in Rust)
        scope.launch {
            while (isActive) {
                if (_playback.value.isPlaying && SystemClock.elapsedRealtime() - lastSeekUptimeMs > 180L) {
                    _positionSec.value = core.getPositionSec()
                }
                delay(100)
            }
        }

        // Doze-proof 1 Hz sleep timer watchdog using CLOCK_BOOTTIME (SystemClock.elapsedRealtime)
        scope.launch {
            while (isActive) {
                val dl = sleepDeadlineElapsedMs
                if (dl != null) {
                    val remMs = dl - SystemClock.elapsedRealtime()
                    if (remMs <= 0L) {
                        sleepDeadlineElapsedMs = null
                        _sleepRemainingSec.value = null
                        core.setSleepTimer(FfiSleepMode.Off)
                        pause()
                        _toast.tryEmit("Sleep timer paused playback")
                    } else {
                        _sleepRemainingSec.value = (remMs + 999L) / 1000L
                    }
                }
                delay(1000)
            }
        }
    }

    private fun loadTrackSidecars(track: FfiTrack) {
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
                if (localLyrics == null && _audioSettings.value?.autoFetchLyrics != false) {
                    _lyricsLoading.value = true
                    runCatching { core.fetchLyricsAsync(tid, false) }
                        .onFailure { _lyricsLoading.value = false }
                } else {
                    _lyricsLoading.value = false
                }
            }
            updateAmbientForTrack(tid)
            _artVersion.value = _artVersion.value + 1L
        }
    }

    fun fetchLyricsManual(trackId: Long) {
        if (!initialized || _lyricsLoading.value) return
        _lyricsLoading.value = true
        scope.launch {
            runCatching { core.fetchLyricsAsync(trackId, true) }
                .onFailure {
                    _lyricsLoading.value = false
                    _toast.tryEmit("Lyrics fetch failed")
                }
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
                    if (!wl.isHeld) wl.acquire(4 * 60 * 60 * 1000L)
                } else {
                    if (wl.isHeld) wl.release()
                }
            }
        }
    }

    private fun requestAudioFocusResult(): Int {
        if (!initialized) return AudioManager.AUDIOFOCUS_REQUEST_FAILED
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
        return audioManager.requestAudioFocus(req)
    }

    private fun abandonAudioFocus() {
        focusRequest?.let { req ->
            runCatching { audioManager.abandonAudioFocusRequest(req) }
        }
    }

    fun play() {
        if (!initialized) return
        when (requestAudioFocusResult()) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
                resumeAfterFocusLoss = false
                core.play()
                updateWakeLock(true)
            }
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> {
                resumeAfterFocusLoss = true
                _toast.tryEmit("Playback will resume after call ends")
            }
            else -> {
                resumeAfterFocusLoss = false
                _toast.tryEmit("Audio focus unavailable")
            }
        }
    }

    fun pause() {
        if (!initialized) return
        resumeAfterFocusLoss = false
        core.pause()
        updateWakeLock(false)
        abandonAudioFocus()
        core.saveSession()
    }

    fun togglePlayPause() {
        if (!initialized) return
        if (_playback.value.isPlaying) pause() else play()
    }

    fun syncFromCore() {
        if (!initialized) return
        val snap = core.getSnapshot()
        _playback.value = snap
        if (SystemClock.elapsedRealtime() - lastSeekUptimeMs > 180L) {
            _positionSec.value = snap.positionSec
        }
        _queue.value = core.getQueue()
        _queueIndex.value = snap.queueIndex?.toInt()
    }

    fun nextTrack() {
        if (!initialized) return
        val wasPlaying = _playback.value.isPlaying
        when (requestAudioFocusResult()) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
                resumeAfterFocusLoss = false
                core.nextTrack()
            }
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> {
                resumeAfterFocusLoss = wasPlaying
                core.nextTrack()
                core.pause()
                updateWakeLock(false)
                _toast.tryEmit("Switched track — paused during call")
            }
            else -> {
                core.nextTrack()
                core.pause()
                updateWakeLock(false)
            }
        }
    }

    fun prevTrack() {
        if (!initialized) return
        val wasPlaying = _playback.value.isPlaying
        when (requestAudioFocusResult()) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
                resumeAfterFocusLoss = false
                core.prevTrack()
            }
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> {
                resumeAfterFocusLoss = wasPlaying
                core.prevTrack()
                core.pause()
                updateWakeLock(false)
                _toast.tryEmit("Switched track — paused during call")
            }
            else -> {
                core.prevTrack()
                core.pause()
                updateWakeLock(false)
            }
        }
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
        when (mode) {
            is FfiSleepMode.Minutes -> {
                val secs = mode.mins.toLong() * 60L
                if (secs > 0L) {
                    sleepDeadlineElapsedMs = SystemClock.elapsedRealtime() + secs * 1000L
                    _sleepRemainingSec.value = secs
                } else {
                    sleepDeadlineElapsedMs = null
                    _sleepRemainingSec.value = null
                }
            }
            else -> {
                sleepDeadlineElapsedMs = null
                _sleepRemainingSec.value = null
            }
        }
        core.setSleepTimer(mode)
    }

    fun playTrackList(trackIds: List<Long>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (!initialized || trackIds.isEmpty()) return
        when (requestAudioFocusResult()) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
                resumeAfterFocusLoss = false
                core.playTrackList(trackIds, startIndex.coerceAtLeast(0).toUInt(), shuffle)
            }
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> {
                resumeAfterFocusLoss = true
                core.playTrackList(trackIds, startIndex.coerceAtLeast(0).toUInt(), shuffle)
                core.pause()
                _toast.tryEmit("Queued — playback will start after call ends")
            }
            else -> {
                _toast.tryEmit("Audio focus unavailable")
            }
        }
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
        synchronized(missingArt) { missingArt.clear() }
    }

    fun refreshEqAndSettings() {
        if (!initialized) return
        _eqState.value = core.getEqState()
        _audioSettings.value = core.getAudioSettings()
    }

    fun refreshLibrary() {
        if (!initialized) return
        _libraryStats.value = core.getLibraryStats()
        _libraryVersion.value = _libraryVersion.value + 1L
    }

    private fun resolveRawArtBytesSync(trackId: Long): ByteArray? {
        val embeddedOrFs = runCatching { core.getCoverArtBytes(trackId) }.getOrNull()
        if (embeddedOrFs != null && embeddedOrFs.isNotEmpty()) return embeddedOrFs
        val path = runCatching { core.getTrackPath(trackId) }.getOrNull() ?: return null
        if (path.isBlank()) return null
        return SafSidecarBridge.findSidecarArtBytes(appContext, path)
    }

    private fun decodeDownsampledBitmap(bytes: ByteArray, maxDim: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val w = bounds.outWidth
        val h = bounds.outHeight
        if (w <= 0 || h <= 0) return null
        var sampleSize = 1
        while (w / sampleSize > maxDim * 2 || h / sampleSize > maxDim * 2) {
            sampleSize *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sampleSize
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) }.getOrNull()
    }

    private fun buildBinderSafeNotificationArt(trackId: Long, rawBytes: ByteArray): ByteArray? {
        // Keep notification artwork well under Android's 1 MB Binder IPC transaction ceiling
        if (rawBytes.size <= 256 * 1024) {
            notifArtCache.put(trackId, rawBytes)
            return rawBytes
        }
        val bmp = decodeDownsampledBitmap(rawBytes, 512) ?: return null
        val compressed = try {
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.JPEG, 85, out)
            out.toByteArray()
        } finally {
            bmp.recycle()
        }
        if (compressed.isNotEmpty()) {
            notifArtCache.put(trackId, compressed)
            return compressed
        }
        return null
    }

    suspend fun loadCoverBitmap(trackId: Long): Bitmap? = withContext(Dispatchers.IO) {
        artCache.get(trackId)?.let { return@withContext it }
        if (synchronized(missingArt) { missingArt.contains(trackId) }) return@withContext null
        val bytes = resolveRawArtBytesSync(trackId)
        if (bytes == null || bytes.isEmpty()) {
            synchronized(missingArt) { missingArt.add(trackId) }
            return@withContext null
        }
        val bmp = decodeDownsampledBitmap(bytes, 1024)
        if (bmp != null) {
            artCache.put(trackId, bmp)
            if (notifArtCache.get(trackId) == null) {
                buildBinderSafeNotificationArt(trackId, bytes)
            }
        } else {
            synchronized(missingArt) { missingArt.add(trackId) }
        }
        bmp
    }

    private suspend fun updateAmbientForTrack(trackId: Long) {
        val bmp = loadCoverBitmap(trackId)
        if (bmp == null) {
            _ambientColor.value = Color(0xFF702256)
            return
        }
        val palette = runCatching { Palette.from(bmp).generate() }.getOrNull()
        val swatch = palette?.vibrantSwatch
            ?: palette?.lightVibrantSwatch
            ?: palette?.mutedSwatch
            ?: palette?.dominantSwatch
        _ambientColor.value = swatch?.rgb?.let { Color(it) } ?: Color(0xFF702256)
    }

    fun getCoverBytesForNotification(trackId: Long): ByteArray? {
        if (!initialized) return null
        notifArtCache.get(trackId)?.let { return it }
        if (synchronized(missingArt) { missingArt.contains(trackId) }) return null
        val shouldStart = synchronized(notifArtInFlight) { notifArtInFlight.add(trackId) }
        if (!shouldStart) return null
        // Resolve off the main thread and refresh MediaSession once ready
        scope.launch {
            try {
                val bytes = resolveRawArtBytesSync(trackId)
                if (bytes != null && bytes.isNotEmpty()) {
                    buildBinderSafeNotificationArt(trackId, bytes)
                    _artVersion.value = _artVersion.value + 1L
                } else {
                    synchronized(missingArt) { missingArt.add(trackId) }
                }
            } finally {
                synchronized(notifArtInFlight) { notifArtInFlight.remove(trackId) }
            }
        }
        return null
    }
}
