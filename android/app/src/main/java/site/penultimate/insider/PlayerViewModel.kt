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
import uniffi.insider_core.StoreException
import uniffi.insider_core.extractReelLink
import uniffi.insider_core.fetchReel
import uniffi.insider_core.reelKey

sealed interface UiState {
    data object Idle : UiState
    data object Loading : UiState
    /** A link from another app (VIEW / share sheet) is being resolved: black screen with a throbber. */
    data object Opening : UiState
    data class Ready(val reel: ReelInfo) : UiState
    data class Error(val message: String) : UiState
}

/**
 * Text shown to the user for a failed load. The generated ReelException has an empty
 * `message` for variants without fields, so each variant is mapped here.
 */
internal fun messageFor(t: Throwable): String = when (t) {
    is ReelException.InvalidUrl -> "That is not a valid Instagram or TikTok video link."
    is ReelException.NotFound -> "This reel is not available. It may have been removed or restricted, or the link is wrong."
    is ReelException.LoginRequired -> "This reel is private or requires login."
    is ReelException.RateLimited -> "The site is rate limiting requests, try again later."
    is ReelException.Network -> "Network error: ${t.detail}"
    is ReelException.ParseFailed -> "Could not extract the video from the site's response."
    is ReelException.Unsupported -> "This is not supported for this photo post yet."
    is ReelException.Storage -> "Could not write the file: ${t.detail}"
    is ReelException.Diagnosed -> "Could not load the reel: ${t.reason}.\nDetails: ${t.detail}"
    is ReelException.DurationMismatch ->
        "The video is ${t.actualMs} ms but ${t.advertisedMs} ms was advertised; " +
            "it may be cut short or ask you to log in."
    else -> t.message?.takeIf { it.isNotBlank() }
        ?: "Something went wrong (${t::class.simpleName}), try again."
}

/** Same as [messageFor] for database errors (generated messages are empty for field-less variants). */
internal fun storeMessageFor(t: Throwable): String = when (t) {
    is StoreException.EmptyName -> "Enter a name."
    is StoreException.DuplicateName -> "A collection with that name already exists."
    is StoreException.NotFound -> "That reel or collection no longer exists."
    is StoreException.Db -> "Database error: ${t.detail}"
    else -> messageFor(t)
}

/** [online] metadata (comments, sound) while the downloaded file of [local] keeps playing. */
internal fun withLocalVideo(online: ReelInfo, local: ReelInfo): ReelInfo =
    online.copy(
        videoUrl = local.videoUrl, videoHeaders = local.videoHeaders, durationMs = null,
        // The file is a video: a mixed carousel must not cover it with its slides.
        slides = emptyList(),
    )

class PlayerViewModel(app: Application) : AndroidViewModel(app) {
    private val _state = MutableStateFlow<UiState>(UiState.Idle)
    val state: StateFlow<UiState> = _state

    private val _link = MutableStateFlow("")
    /** Text of the link field. Lives here so intents and the clipboard can fill it. */
    val link: StateFlow<String> = _link

    private val _warning = MutableStateFlow<String?>(null)
    val warning: StateFlow<String?> = _warning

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
    fun open(raw: String, external: Boolean = false) {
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
        load(cleaned, external)
    }

    /** Link from another app: show the black [UiState.Opening] screen, not the home screen. */
    fun openExternal(raw: String) = open(raw, external = true)

    /** Resolves the link in Rust (which strips tracking params first) and starts playback. */
    fun load(link: String, external: Boolean = false) {
        job?.cancel()
        reelPlayer.pause()
        _warning.value = null
        _state.value = if (external) UiState.Opening else UiState.Loading
        job = viewModelScope.launch {
            try {
                val local = withContext(Dispatchers.IO) { downloadedCopy(link) }
                val reel = local ?: withContext(Dispatchers.IO) { fetchReel(link) }
                if (reel.slides.isEmpty()) {
                    reelPlayer.play(reel.videoUrl, reel.videoHeaders, reel.durationMs?.toLong(), autoplay = foreground)
                } else {
                    // Photos only: drop the previous video, there is nothing to play.
                    reelPlayer.stop()
                }
                _state.value = UiState.Ready(reel)
                if (local != null) addOnlineDetails(link, local)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val message = messageFor(e)
                Log.w("insider", "load failed: $message", e)
                _state.value = UiState.Error(message)
            }
        }
    }

    /** The downloaded post behind [link], if any; it plays without the network. */
    private fun downloadedCopy(link: String): ReelInfo? = try {
        reelKey(link)?.let { Library.store(getApplication()).offlineReel(it) }
    } catch (e: Exception) {
        Log.w("insider", "could not read the downloaded copy", e)
        null
    }

    /** Comments and sound are not stored: fetch them when online, without restarting playback. */
    private suspend fun addOnlineDetails(link: String, local: ReelInfo) {
        val online = try {
            withContext(Dispatchers.IO) { fetchReel(link) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.i("insider", "no online details: ${messageFor(e)}")
            return
        }
        val shown = (_state.value as? UiState.Ready)?.reel?.shortcode
        if (shown == online.shortcode) _state.value = UiState.Ready(withLocalVideo(online, local))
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
