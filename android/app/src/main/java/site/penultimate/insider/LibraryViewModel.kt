package site.penultimate.insider

import android.app.Application
import android.util.Log
import android.widget.Toast
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.await
import java.io.File
import java.util.UUID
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
import uniffi.insider_core.cacheThumbnail

/** Saved reels and collections. The database lives in Rust; every call runs off the main thread. */
class LibraryViewModel(app: Application) : AndroidViewModel(app) {
    private val store: Store by lazy { Library.store(app) }
    private val work = WorkManager.getInstance(app)

    private val _saved = MutableStateFlow<List<SavedReel>>(emptyList())
    val saved: StateFlow<List<SavedReel>> = _saved

    private val _collections = MutableStateFlow<List<Collection>>(emptyList())
    val collections: StateFlow<List<Collection>> = _collections

    /** Shortcodes of every saved reel (ignores the collection filter), for the bookmark icon. */
    private val _savedCodes = MutableStateFlow<Set<String>>(emptySet())
    val savedCodes: StateFlow<Set<String>> = _savedCodes

    /** Shortcodes of the posts with a downloaded video. */
    private val _downloaded = MutableStateFlow<Set<String>>(emptySet())
    val downloaded: StateFlow<Set<String>> = _downloaded

    /** Running downloads: shortcode to percent done. */
    private val _downloads = MutableStateFlow<Map<String, Int>>(emptyMap())
    val downloads: StateFlow<Map<String, Int>> = _downloads

    /** Collection filter of the saved list; null shows every saved reel. */
    private val _filter = MutableStateFlow<Long?>(null)
    val filter: StateFlow<Long?> = _filter

    private val _message = MutableStateFlow<String?>(null)
    val message: StateFlow<String?> = _message

    init {
        refresh()
        watchDownloads()
    }

    private fun toast(text: String) =
        Toast.makeText(getApplication<Application>(), text, Toast.LENGTH_LONG).show()

    private fun watchDownloads() {
        val reported = mutableSetOf<UUID>()
        viewModelScope.launch {
            work.getWorkInfosByTagFlow(DOWNLOAD_TAG).collect { infos ->
                _downloads.value = infos.filter { !it.state.isFinished }.mapNotNull { info ->
                    downloadKey(info.tags)?.let { it to info.progress.getInt(DATA_PERCENT, 0) }
                }.toMap()
                val finished = infos.filter { it.state.isFinished && reported.add(it.id) }
                if (finished.isEmpty()) return@collect
                finished.forEach { info ->
                    when (info.state) {
                        WorkInfo.State.SUCCEEDED -> toast("Downloaded")
                        WorkInfo.State.FAILED ->
                            toast("Download failed: ${info.outputData.getString(DATA_ERROR) ?: "unknown error"}")
                        else -> {}
                    }
                }
                // Finished work is reported once; do not keep it around for the next start.
                work.pruneWork()
                reload()
            }
        }
    }

    fun dismissMessage() { _message.value = null }

    fun setFilter(id: Long?) { _filter.value = id; refresh() }

    /** Runs [block] on IO, then reloads the lists; a failure becomes [message]. */
    private fun run(then: () -> Unit = {}, block: suspend () -> Unit) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { block() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _message.value = storeMessageFor(e)
            }
            reload()
            then()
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
                val all = if (filter == null) visible else store.listSaved(null)
                _savedCodes.value = all.map { it.shortcode }.toSet()
                _downloaded.value = all.filter { it.localPath != null }.map { it.shortcode }.toSet()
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
        keepThumbnail(reel)
    }

    /** CDN thumbnail links expire, so a saved post keeps its own copy. Best effort. */
    private fun keepThumbnail(reel: ReelInfo) {
        val url = reel.thumbnailUrl ?: return
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) {
                    val path = cacheThumbnail(url, Library.downloadsDir(getApplication()), reel.shortcode)
                    store.setThumbnail(reel.shortcode, path)
                }
                reload()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("insider", "could not keep the thumbnail: ${storeMessageFor(e)}")
            }
        }
    }

    /** Removes the post with its files; [then] runs afterwards on the main thread. */
    fun unsave(shortcode: String, then: () -> Unit = {}) = run(then) {
        // Wait until the download is stopped, so it cannot record the post again.
        work.cancelDownload(shortcode).await()
        Library.writes.withLock { store.unsaveReel(shortcode) }
    }

    fun download(url: String, shortcode: String) = work.download(url, shortcode)

    fun cancelDownload(shortcode: String) {
        work.cancelDownload(shortcode)
    }

    fun removeDownload(shortcode: String, then: () -> Unit = {}) =
        run(then) { store.removeDownload(shortcode) }

    fun saveToGallery(shortcode: String) {
        if (!canSaveToGallery) return
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) {
                    val path = checkNotNull(store.getSaved(shortcode)?.localPath) { "The video is not downloaded." }
                    copyToGallery(getApplication(), File(path))
                }
                toast("Saved to Movies/InSider")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                toast("Could not save to the gallery: ${storeMessageFor(e)}")
            }
        }
    }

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
