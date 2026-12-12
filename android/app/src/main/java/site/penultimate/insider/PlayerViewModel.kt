package site.penultimate.insider

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.insider_core.ReelException
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.extractReelLink
import uniffi.insider_core.fetchReel
import uniffi.insider_core.normalizeUrl

sealed interface UiState {
    data object Idle : UiState
    data object Loading : UiState
    data class Ready(val reel: ReelInfo) : UiState
    data class Error(val message: String) : UiState
}

/**
 * Text shown to the user for a failed load. The generated ReelException has an empty
 * `message` for variants without fields, so each variant is mapped here.
 */
internal fun messageFor(t: Throwable): String = when (t) {
    is ReelException.InvalidUrl -> "That is not a valid Instagram reel link."
    is ReelException.NotFound -> "Reel not found (deleted or wrong link)."
    is ReelException.LoginRequired -> "This reel is private or requires login."
    is ReelException.RateLimited -> "Instagram is rate limiting requests, try again later."
    is ReelException.Network -> "Network error: ${t.detail}"
    is ReelException.ParseFailed -> "Could not extract the video from Instagram's response."
    is ReelException.Diagnosed -> "Could not load the reel: ${t.reason}.\nDetails: ${t.detail}"
    is ReelException.DurationMismatch ->
        "The video is ${t.actualMs} ms but ${t.advertisedMs} ms was advertised; " +
            "it may be cut short or ask you to log in."
    else -> t.message?.takeIf { it.isNotBlank() }
        ?: "Something went wrong (${t::class.simpleName}), try again."
}

class PlayerViewModel(app: Application) : AndroidViewModel(app) {
    private val _state = MutableStateFlow<UiState>(UiState.Idle)
    val state: StateFlow<UiState> = _state

    private val _link = MutableStateFlow("")
    /** Text of the link field. Lives here so intents and the clipboard can fill it. */
    val link: StateFlow<String> = _link

    private val _warning = MutableStateFlow<String?>(null)
    val warning: StateFlow<String?> = _warning

    /** Transport for Rust: the platform HTTP stack (and cookie jar), see [OkHttpReelClient]. */
    private val httpClient = OkHttpReelClient()

    val reelPlayer = ReelPlayer(app) { _warning.value = it }
    private var job: Job? = null

    /** Whether the screen is started; a load that finishes while stopped must not autoplay. */
    @Volatile private var foreground = true

    fun setForeground(value: Boolean) {
        foreground = value
        if (!value) reelPlayer.pause()
    }

    fun setLink(value: String) { _link.value = value }

    /**
     * Single entry point for every link source (typed, pasted, VIEW intent, share sheet).
     * [raw] may be a bare link or free text containing one; Rust finds and cleans it.
     */
    fun open(raw: String) {
        val cleaned = try {
            extractReelLink(raw)
        } catch (e: ReelException) {
            _link.value = raw.trim()
            job?.cancel()
            reelPlayer.pause()
            _warning.value = null
            _state.value = UiState.Error(messageFor(e))
            return
        }
        _link.value = cleaned
        load(cleaned)
    }

    /** Resolves the link in Rust (which strips tracking params first) and starts playback. */
    fun load(link: String) {
        job?.cancel()
        reelPlayer.pause()
        _warning.value = null
        _state.value = UiState.Loading
        job = viewModelScope.launch {
            try {
                val reel = withContext(Dispatchers.IO) { fetchReel(link, httpClient) }
                reelPlayer.play(reel.videoUrl, reel.durationMs?.toLong(), autoplay = foreground)
                _state.value = UiState.Ready(reel)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val message = messageFor(e)
                Log.w("insider", "load failed: $message", e)
                if (e is ReelException.Diagnosed) {
                    // Temporary diagnostics (429 on phone, works in Firefox): see ReelProbe.
                    launch(Dispatchers.IO) { runCatching { ReelProbe.run(normalizeUrl(link)) } }
                }
                _state.value = UiState.Error(message)
            }
        }
    }

    /** Leaves the reel view: stops playback and returns to the home screen. */
    fun close() {
        job?.cancel()
        reelPlayer.stop()
        _warning.value = null
        _state.value = UiState.Idle
    }

    override fun onCleared() { reelPlayer.release() }
}
