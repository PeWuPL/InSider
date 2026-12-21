package site.penultimate.insider

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.net.URLEncoder
import uniffi.insider_core.Music

/** A place to look a song up. Instagram gives no track id, so these are searches, not direct links. */
internal data class MusicLink(val label: String, val url: String)

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

/** Search links for a licensed song; none for original audio (there is no song to find). */
internal fun musicLinks(music: Music): List<MusicLink> {
    if (music.isOriginal) return emptyList()
    val q = listOfNotNull(music.artist, music.title).joinToString(" ")
    return listOf(
        MusicLink("Search on YouTube", "https://www.youtube.com/results?search_query=${enc(q)}"),
        MusicLink("Search on YouTube Music", "https://music.youtube.com/search?q=${enc(q)}"),
        // Path segment: spaces must be %20, not '+'.
        MusicLink("Search on Spotify", "https://open.spotify.com/search/${enc(q).replace("+", "%20")}"),
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MusicSheet(music: Music, onDismiss: () -> Unit) {
    val context = LocalContext.current
    var failed by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp).navigationBarsPadding()) {
            Text(if (music.isOriginal) "Original audio" else "Music", style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(8.dp))
            Text(music.title, style = MaterialTheme.typography.titleMedium)
            music.artist?.let {
                Text(
                    if (music.isOriginal) "by $it" else it,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (music.isOriginal) {
                Spacer(Modifier.height(8.dp))
                Text(
                    "Made by the author of this reel, so there is no song to look up.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            musicLinks(music).forEach { link ->
                TextButton(onClick = {
                    failed = !runCatching {
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link.url)))
                    }.isSuccess
                }) { Text(link.label) }
            }
            if (failed) Text("No app found to open the link.", color = MaterialTheme.colorScheme.error)
        }
    }
}

/** Music-note glyph (material-icons-core has none). */
internal val MusicIcon: ImageVector = ImageVector.Builder(
    "MusicNote", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(12f, 3f); verticalLineToRelative(10.55f)
        curveToRelative(-0.59f, -0.34f, -1.27f, -0.55f, -2f, -0.55f)
        curveToRelative(-2.21f, 0f, -4f, 1.79f, -4f, 4f); reflectiveCurveToRelative(1.79f, 4f, 4f, 4f)
        reflectiveCurveToRelative(4f, -1.79f, 4f, -4f); verticalLineTo(7f); horizontalLineToRelative(4f)
        verticalLineTo(3f); horizontalLineToRelative(-6f); close()
    }
}.build()
