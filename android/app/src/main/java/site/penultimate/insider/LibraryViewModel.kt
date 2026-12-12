package site.penultimate.insider

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.insider_core.Collection
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.SavedReel
import uniffi.insider_core.Store

/** Saved reels and collections. The database lives in Rust; every call runs off the main thread. */
class LibraryViewModel(app: Application) : AndroidViewModel(app) {
    private val store: Store by lazy { Store.open(app.filesDir.absolutePath) }

    private val _saved = MutableStateFlow<List<SavedReel>>(emptyList())
    val saved: StateFlow<List<SavedReel>> = _saved

    private val _collections = MutableStateFlow<List<Collection>>(emptyList())
    val collections: StateFlow<List<Collection>> = _collections

    /** Shortcodes of every saved reel (ignores the collection filter), for the bookmark icon. */
    private val _savedCodes = MutableStateFlow<Set<String>>(emptySet())
    val savedCodes: StateFlow<Set<String>> = _savedCodes

    /** Collection filter of the saved list; null shows every saved reel. */
    private val _filter = MutableStateFlow<Long?>(null)
    val filter: StateFlow<Long?> = _filter

    private val _message = MutableStateFlow<String?>(null)
    val message: StateFlow<String?> = _message

    init { refresh() }

    fun dismissMessage() { _message.value = null }

    fun setFilter(id: Long?) { _filter.value = id; refresh() }

    /** Runs [block] on IO, then reloads the lists; a failure becomes [message]. */
    private fun run(block: suspend () -> Unit) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { block() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _message.value = storeMessageFor(e)
            }
            reload()
        }
    }

    fun refresh() = run {}

    private val reloadLock = kotlinx.coroutines.sync.Mutex()

    private suspend fun reload() {
        try {
            reloadLock.withLock { withContext(Dispatchers.IO) {
                val collections = store.listCollections()
                // A deleted collection must not leave the list filtered by it.
                val filter = _filter.value?.takeIf { id -> collections.any { it.id == id } }
                _filter.value = filter
                _collections.value = collections
                val visible = store.listSaved(filter)
                _saved.value = visible
                _savedCodes.value = (if (filter == null) visible else store.listSaved(null))
                    .map { it.shortcode }.toSet()
            } }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            _message.value = storeMessageFor(e)
        }
    }

    /** Memberships of [shortcode] (empty when unsaved), for the save sheet. */
    suspend fun membershipsOf(shortcode: String): Pair<Boolean, Set<Long>>? = try {
        withContext(Dispatchers.IO) { store.isSaved(shortcode) to store.collectionsOf(shortcode).toSet() }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        _message.value = storeMessageFor(e)
        null
    }

    /** Saves [reel] (if needed) and makes its collection memberships exactly [collectionIds]. */
    fun saveTo(reel: ReelInfo, collectionIds: Set<Long>) = run {
        store.saveReel(reel)
        val current = store.collectionsOf(reel.shortcode).toSet()
        (collectionIds - current).forEach { store.addToCollection(reel.shortcode, it) }
        (current - collectionIds).forEach { store.removeFromCollection(reel.shortcode, it) }
    }

    fun unsave(shortcode: String) = run { store.unsaveReel(shortcode) }

    /** Creates a collection; [onCreated] gets its id on the main thread. */
    fun createCollection(name: String, onCreated: (Long) -> Unit = {}) {
        viewModelScope.launch {
            try {
                val c = withContext(Dispatchers.IO) { store.createCollection(name) }
                reload()
                onCreated(c.id)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _message.value = storeMessageFor(e)
            }
        }
    }

    fun renameCollection(id: Long, name: String) = run { store.renameCollection(id, name) }

    /** Deletes the collection only; its reels stay saved. */
    fun deleteCollection(id: Long) = run { store.deleteCollection(id) }

    fun removeFromCollection(shortcode: String, id: Long) = run { store.removeFromCollection(shortcode, id) }
}
