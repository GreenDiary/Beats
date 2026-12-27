package com.greendiary.beats.core

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.util.LruCache
import androidx.compose.ui.graphics.Color
import androidx.core.content.ContextCompat
import androidx.palette.graphics.Palette
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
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
    private var focusRequest: AudioFocusRequest? = null
    private var resumeAfterFocusLoss = false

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

    private val _queue = MutableStateFlow<List<FfiTrack>>(emptyList())
    val queue: StateFlow<List<FfiTrack>> = _queue.asStateFlow()

    private val _queueIndex = MutableStateFlow<Int?>(null)
    val queueIndex: StateFlow<Int?> = _queueIndex.asStateFlow()

    private val _lyrics = MutableStateFlow<FfiLyrics?>(null)
    val lyrics: StateFlow<FfiLyrics?> = _lyrics.asStateFlow()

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

    private val _ambientColor = MutableStateFlow(Color(0xFF1ED760))
    val ambientColor: StateFlow<Color> = _ambientColor.asStateFlow()

    private val _toast = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val toast: SharedFlow<String> = _toast.asSharedFlow()

    private val artCache = object : LruCache<Long, Bitmap>(24 * 1024) {
        override fun sizeOf(key: Long, value: Bitmap): Int = (value.byteCount / 1024).coerceAtLeast(1)
    }
    private val missingArt = HashSet<Long>()
    private var lastLoadedTrackId: Long? = null

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        if (!initialized) return@OnAudioFocusChangeListener
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeAfterFocusLoss = false
                core.setAudioDucking(false)
                core.pause()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                resumeAfterFocusLoss = _playback.value.isPlaying
                core.setAudioDucking(false)
                core.pause()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                core.setAudioDucking(true)
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                core.setAudioDucking(false)
                if (resumeAfterFocusLoss) {
                    resumeAfterFocusLoss = false
                    core.play()
                }
            }
        }
    }

    private val noisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && initialized) {
                core.pause()
                core.reopenOutput()
            }
        }
    }

    @Synchronized
    fun ensureInit(context: Context) {
        if (initialized) return
        appContext = context.applicationContext
        audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager

        val listener = object : BeatsEventListener {
            override fun onPlaybackChanged(snapshot: FfiPlaybackSnapshot) {
                _playback.value = snapshot
                _positionSec.value = snapshot.positionSec
                val tid = snapshot.currentTrack?.id
                if (tid != lastLoadedTrackId) {
                    lastLoadedTrackId = tid
                    if (tid != null) {
                        _lyrics.value = core.getLyricsLocal(tid)
                        core.fetchLyricsAsync(tid)
                        scope.launch { updateAmbientForTrack(tid) }
                    } else {
                        _lyrics.value = null
                        _ambientColor.value = Color(0xFF1ED760)
                    }
                }
            }

            override fun onQueueChanged(queue: List<FfiTrack>, currentIndex: UInt?) {
                _queue.value = queue
                _queueIndex.value = currentIndex?.toInt()
            }

            override fun onLyricsLoaded(trackId: Long, lyrics: FfiLyrics?) {
                if (_playback.value.currentTrack?.id == trackId) {
                    _lyrics.value = lyrics
                }
            }

            override fun onScanProgress(scanned: UInt, total: UInt, finished: Boolean) {
                _scanProgress.value = ScanProgressState(
                    running = !finished,
                    scanned = scanned.toInt(),
                    total = total.toInt(),
                )
                if (finished) {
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

        refreshEqAndSettings()
        refreshLibrary()
        core.restoreSession()
        _playback.value = core.getSnapshot()
        _queue.value = core.getQueue()
        _queueIndex.value = _playback.value.queueIndex?.toInt()

        // 250 ms position & sleep-timer ticker while playing
        scope.launch {
            while (isActive) {
                if (_playback.value.isPlaying) {
                    _positionSec.value = core.getPositionSec()
                }
                delay(250)
            }
        }
    }

    fun requestAudioFocus(): Boolean {
        if (!initialized) return false
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attrs)
            .setOnAudioFocusChangeListener(focusListener)
            .build()
        focusRequest = req
        return audioManager.requestAudioFocus(req) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
    }

    fun play() {
        if (!initialized) return
        requestAudioFocus()
        core.play()
    }

    fun pause() {
        if (!initialized) return
        core.pause()
        core.saveSession()
    }

    fun togglePlayPause() {
        if (!initialized) return
        if (_playback.value.isPlaying) pause() else play()
    }

    fun playTrackList(trackIds: List<Long>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (!initialized || trackIds.isEmpty()) return
        requestAudioFocus()
        core.playTrackList(trackIds, startIndex.coerceAtLeast(0).toUInt(), shuffle)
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

    suspend fun loadCoverBitmap(trackId: Long): Bitmap? = withContext(Dispatchers.IO) {
        artCache.get(trackId)?.let { return@withContext it }
        if (synchronized(missingArt) { missingArt.contains(trackId) }) return@withContext null
        val bytes = runCatching { core.getCoverArtBytes(trackId) }.getOrNull()
        if (bytes == null || bytes.isEmpty()) {
            synchronized(missingArt) { missingArt.add(trackId) }
            return@withContext null
        }
        val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        if (bmp != null) {
            artCache.put(trackId, bmp)
        } else {
            synchronized(missingArt) { missingArt.add(trackId) }
        }
        bmp
    }

    private suspend fun updateAmbientForTrack(trackId: Long) {
        val bmp = loadCoverBitmap(trackId)
        if (bmp == null) {
            _ambientColor.value = Color(0xFF1ED760)
            return
        }
        val palette = runCatching { Palette.from(bmp).generate() }.getOrNull()
        val swatch = palette?.vibrantSwatch
            ?: palette?.lightVibrantSwatch
            ?: palette?.mutedSwatch
            ?: palette?.dominantSwatch
        _ambientColor.value = swatch?.rgb?.let { Color(it) } ?: Color(0xFF1ED760)
    }

    fun getCoverBytes(trackId: Long): ByteArray? =
        if (initialized) runCatching { core.getCoverArtBytes(trackId) }.getOrNull() else null
}
