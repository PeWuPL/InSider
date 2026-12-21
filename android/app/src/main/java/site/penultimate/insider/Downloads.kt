package site.penultimate.insider

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.Operation
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.io.File
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.insider_core.Download
import uniffi.insider_core.DownloadProgress
import uniffi.insider_core.Store
import uniffi.insider_core.downloadReel

/** One database connection for the UI and the download worker. */
internal object Library {
    @Volatile private var store: Store? = null

    fun store(context: Context): Store = store ?: synchronized(this) {
        store ?: Store.open(context.applicationContext.filesDir.absolutePath).also { store = it }
    }

    /** Held while a download is recorded and while a post is removed, so they cannot interleave. */
    val writes = Mutex()

    /** Downloaded videos and thumbnails: private, and too big for Android's app backup. */
    fun downloadsDir(context: Context): String = File(context.noBackupFilesDir, "downloads").absolutePath
}

internal const val DOWNLOAD_TAG = "download"
private const val KEY_TAG = "key:"
internal const val DATA_PERCENT = "percent"
internal const val DATA_ERROR = "error"
private const val DATA_URL = "url"

/** The storage key a download's work was tagged with. */
internal fun downloadKey(tags: Set<String>): String? =
    tags.firstOrNull { it.startsWith(KEY_TAG) }?.removePrefix(KEY_TAG)

private fun workName(key: String) = "$DOWNLOAD_TAG:$key"

/** Queues a download of [url]; asking again while it runs does nothing. */
internal fun WorkManager.download(url: String, key: String) {
    val request = OneTimeWorkRequestBuilder<DownloadWorker>()
        .setInputData(workDataOf(DATA_URL to url))
        .addTag(DOWNLOAD_TAG)
        .addTag(KEY_TAG + key)
        .build()
    enqueueUniqueWork(workName(key), ExistingWorkPolicy.KEEP, request)
}

internal fun WorkManager.cancelDownload(key: String): Operation = cancelUniqueWork(workName(key))

/** Downloads a post and records it in the library (saving it if it was not saved yet). */
class DownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val url = inputData.getString(DATA_URL) ?: return@withContext Result.failure()
        var done: Download? = null
        var recorded = false
        try {
            val progress = object : DownloadProgress {
                override fun onProgress(percent: UByte) {
                    setProgressAsync(workDataOf(DATA_PERCENT to percent.toInt()))
                }
            }
            val download = downloadReel(url, Library.downloadsDir(applicationContext), progress)
            done = download
            Library.writes.withLock {
                // Removing the post cancels this work first; it must not bring the post back.
                ensureActive()
                val store = Library.store(applicationContext)
                store.saveReel(download.reel)
                store.setDownload(download.reel.shortcode, download.videoPath, download.thumbnailPath)
                recorded = true
            }
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val message = storeMessageFor(e)
            Log.w("insider", "download failed: $message", e)
            Result.failure(workDataOf(DATA_ERROR to message))
        } finally {
            if (!recorded) done?.let(::discard)
        }
    }

    /** Deletes the files of a download that did not make it into the library. */
    private fun discard(download: Download) {
        File(download.videoPath).delete()
        // A post saved earlier keeps using its thumbnail.
        val saved = runCatching { Library.store(applicationContext).isSaved(download.reel.shortcode) }
        if (saved.getOrDefault(true)) return
        download.thumbnailPath?.let { File(it).delete() }
    }
}

/** Gallery export needs no permission from Android 10 on. */
internal val canSaveToGallery = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q

/** Copies a downloaded video to `Movies/InSider`, where the gallery shows it. */
@RequiresApi(Build.VERSION_CODES.Q)
internal fun copyToGallery(context: Context, video: File) {
    val resolver = context.contentResolver
    val values = ContentValues().apply {
        put(MediaStore.Video.Media.DISPLAY_NAME, "insider-${video.name}")
        put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
        put(MediaStore.Video.Media.RELATIVE_PATH, "${Environment.DIRECTORY_MOVIES}/InSider")
        put(MediaStore.Video.Media.IS_PENDING, 1)
    }
    val collection = MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
    val uri = checkNotNull(resolver.insert(collection, values)) { "The gallery refused the video." }
    try {
        checkNotNull(resolver.openOutputStream(uri)).use { out -> video.inputStream().use { it.copyTo(out) } }
        resolver.update(uri, ContentValues().apply { put(MediaStore.Video.Media.IS_PENDING, 0) }, null, null)
    } catch (e: Exception) {
        resolver.delete(uri, null, null)
        throw e
    }
}

/**
 * Menu entries for a post's download: start it, cancel it, or use the downloaded file.
 * [percent] is null when no download is running.
 */
@Composable
internal fun DownloadMenuItems(
    downloaded: Boolean,
    percent: Int?,
    close: () -> Unit,
    onDownload: () -> Unit,
    onCancel: () -> Unit,
    onRemove: () -> Unit,
    onGallery: () -> Unit,
) {
    @Composable
    fun item(label: String, action: () -> Unit) =
        DropdownMenuItem(text = { Text(label) }, onClick = { close(); action() })
    when {
        percent != null -> item("Cancel download", onCancel)
        downloaded -> {
            if (canSaveToGallery) item("Save to gallery", onGallery)
            item("Delete download", onRemove)
        }
        else -> item("Download", onDownload)
    }
}

/** Download glyph (material-icons-core has none). */
internal val DownloadIcon: ImageVector = ImageVector.Builder(
    "Download", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(19f, 9f); horizontalLineToRelative(-4f); verticalLineTo(3f); horizontalLineTo(9f)
        verticalLineToRelative(6f); horizontalLineTo(5f); lineToRelative(7f, 7f); close()
        moveTo(5f, 18f); verticalLineToRelative(2f); horizontalLineToRelative(14f); verticalLineToRelative(-2f); close()
    }
}.build()
