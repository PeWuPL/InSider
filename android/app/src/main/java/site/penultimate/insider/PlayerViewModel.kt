package site.penultimate.insider

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.fetchReel

sealed interface UiState {
    data object Idle : UiState
    data object Loading : UiState
    data class Ready(val reel: ReelInfo) : UiState
    data class Error(val message: String) : UiState
}

/** Text shown to the user for a failed load (ReelError messages are already readable). */
internal fun messageFor(t: Throwable): String =
    t.message?.takeIf { it.isNotBlank() } ?: "Something went wrong, try again."

class PlayerViewModel(app: Application) : AndroidViewModel(app) {
    private val _state = MutableStateFlow<UiState>(UiState.Idle)
    val state: StateFlow<UiState> = _state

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

    /** Resolves the link in Rust (which strips tracking params first) and starts playback. */
    fun load(link: String) {
        job?.cancel()
        reelPlayer.pause()
        _warning.value = null
        _state.value = UiState.Loading
        job = viewModelScope.launch {
            try {
                val reel = withContext(Dispatchers.IO) { fetchReel(link) }
                reelPlayer.play(reel.videoUrl, reel.durationMs?.toLong(), autoplay = foreground)
                _state.value = UiState.Ready(reel)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _state.value = UiState.Error(messageFor(e))
            }
        }
    }

    override fun onCleared() { reelPlayer.release() }
}
