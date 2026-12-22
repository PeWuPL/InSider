package site.penultimate.insider

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import coil3.compose.AsyncImage
import coil3.compose.AsyncImagePainter

/** The slides of a photo post, swiped by hand (they have no sound to follow). */
@Composable
internal fun PhotoPager(slides: List<String>, state: PagerState, modifier: Modifier = Modifier) {
    // The next slide loads ahead, so a swipe does not land on a throbber.
    HorizontalPager(state, modifier, beyondViewportPageCount = 1) { page ->
        Photo(slides[page], "Photo ${page + 1} of ${slides.size}")
    }
}

@Composable
private fun Photo(url: String, description: String) {
    var attempt by remember(url) { mutableIntStateOf(0) }
    key(url, attempt) {
        var state by remember { mutableStateOf<AsyncImagePainter.State>(AsyncImagePainter.State.Empty) }
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            AsyncImage(
                model = url,
                contentDescription = description,
                onState = { state = it },
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize(),
            )
            when (state) {
                is AsyncImagePainter.State.Error -> TextButton(onClick = { attempt++ }) {
                    Text("Could not load the photo. Tap to retry.", color = Color.White)
                }
                is AsyncImagePainter.State.Success -> {}
                else -> CircularProgressIndicator(color = Color.White)
            }
        }
    }
}
