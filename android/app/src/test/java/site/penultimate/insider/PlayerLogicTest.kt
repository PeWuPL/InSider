package site.penultimate.insider

import androidx.media3.common.C
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import android.content.Intent
import uniffi.insider_core.ReelException
import uniffi.insider_core.StoreException

class PlayerLogicTest {
    @Test fun durationWithinToleranceHasNoWarning() {
        assertNull(durationWarning(10_400, 10_000))
        assertNull(durationWarning(C.TIME_UNSET, 10_000))
    }

    @Test fun durationMismatchWarns() {
        assertNotNull(durationWarning(3_000, 10_000))
    }

    @Test fun errorMessageFallsBack() {
        assertEquals("boom", messageFor(RuntimeException("boom")))
        assertEquals("Something went wrong (RuntimeException), try again.", messageFor(RuntimeException()))
    }

    @Test fun reelErrorsHaveOwnMessages() {
        val errors = listOf(
            ReelException.InvalidUrl(), ReelException.NotFound(), ReelException.LoginRequired(),
            ReelException.RateLimited(), ReelException.Network("timeout"), ReelException.ParseFailed(),
            ReelException.DurationMismatch(10_000UL, 3_000UL), ReelException.Unsupported(), ReelException.Storage("disk full"),
            ReelException.Diagnosed("reel is private or requires login", "page: HTTP 403"),
        )
        val messages = errors.map { messageFor(it) }
        assertEquals(errors.size, messages.toSet().size)
        messages.forEach { assert(!it.startsWith("Something went wrong")) }
        assertEquals("Network error: timeout", messageFor(ReelException.Network("timeout")))
    }

    @Test fun storeErrorsHaveOwnMessages() {
        val errors = listOf(
            StoreException.EmptyName(), StoreException.DuplicateName(),
            StoreException.NotFound(), StoreException.Db("disk full"),
        )
        val messages = errors.map { storeMessageFor(it) }
        assertEquals(errors.size, messages.toSet().size)
        messages.forEach { assert(!it.startsWith("Something went wrong")) }
        assertEquals("Database error: disk full", storeMessageFor(StoreException.Db("disk full")))
    }

    @Test fun downloadWorkIsTaggedWithTheKey() {
        assertEquals("tt:123", downloadKey(setOf("download", "key:tt:123", "site.Worker")))
        assertNull(downloadKey(setOf("download")))
    }

    @Test fun onlineDetailsKeepTheDownloadedVideo() {
        val online = uniffi.insider_core.ReelInfo(
            "A", "https://a", "https://cdn/v", mapOf("Cookie" to "x"), null, "new", null, 1_000UL, 3UL,
            emptyList(), null, "9", "cursor", listOf("https://cdn/1.jpg"),
        )
        val local = online.copy(videoUrl = "file:///a.mp4", videoHeaders = emptyMap(), caption = "old")
        val merged = withLocalVideo(online, local)
        assertEquals("file:///a.mp4", merged.videoUrl)
        assertEquals(emptyMap<String, String>(), merged.videoHeaders)
        assertNull(merged.durationMs)
        assertEquals(emptyList<String>(), merged.slides)
        assertEquals("new", merged.caption)
        assertEquals("cursor", merged.commentsCursor)
    }

    @Test fun pagingContinuesPastPagesWithoutTextComments() {
        assertEquals("40", cursorAfter("20", "40", received = 0, added = 0))
        assertEquals("40", cursorAfter("20", "40", received = 5, added = 2))
        assertNull(cursorAfter("20", "40", received = 5, added = 0)) // all shown already
        assertNull(cursorAfter("20", "20", received = 0, added = 0)) // cursor did not move
        assertNull(cursorAfter("20", null, received = 5, added = 5))
    }

    @Test fun formatsTime() {
        assertEquals("0:00", formatTime(-5))
        assertEquals("1:05", formatTime(65_400))
    }

    @Test fun incomingTextPicksTheRightField() {
        assertEquals("https://x", incomingText(Intent.ACTION_VIEW, "https://x", "ignored"))
        assertEquals("shared", incomingText(Intent.ACTION_SEND, "ignored", "shared"))
        assertNull(incomingText(Intent.ACTION_MAIN, "https://x", "shared"))
        assertNull(incomingText(Intent.ACTION_SEND, null, "  "))
        assertNull(incomingText(null, null, null))
    }

    @Test fun commentAgeIsCompact() {
        assertEquals("now", formatAge(1_000, 1_030))
        assertEquals("5m", formatAge(1_000, 1_300))
        assertEquals("3h", formatAge(0, 3 * 3_600 + 5))
        assertEquals("2d", formatAge(0, 2 * 86_400))
        assertEquals("2w", formatAge(0, 15 * 86_400))
        assertEquals("1y", formatAge(0, 366 * 86_400))
        assertEquals("now", formatAge(2_000, 1_000)) // clock skew
    }

    @Test fun commentsSummaryShowsPartialLists() {
        assertEquals("1 comment", commentsSummary(1, 1))
        assertEquals("8 comments", commentsSummary(8, null))
        assertEquals("11 comments", commentsSummary(11, null))
        assertEquals("101 comments", commentsSummary(101, 101))
        assertEquals("Showing 8 of 120 comments", commentsSummary(8, 120))
    }

    @Test fun songLinksSearchArtistAndTitle() {
        val links = musicLinks(uniffi.insider_core.Music("Song & Dance", "The Band", false))
        assertEquals(3, links.size)
        assertEquals("https://www.youtube.com/results?search_query=The+Band+Song+%26+Dance", links[0].url)
        assertEquals("https://music.youtube.com/search?q=The+Band+Song+%26+Dance", links[1].url)
        assertEquals("https://open.spotify.com/search/The%20Band%20Song%20%26%20Dance", links[2].url)
        assertEquals("https://www.youtube.com/results?search_query=Solo", musicLinks(uniffi.insider_core.Music("Solo", null, false))[0].url)
    }

    @Test fun originalAudioHasNoLinks() {
        assertEquals(emptyList<MusicLink>(), musicLinks(uniffi.insider_core.Music("Original audio", "x", true)))
    }

    @Test fun loadedCommentPagesAreMergedWithoutDuplicates() {
        val a = uniffi.insider_core.Comment("1", "a", "one", 0UL, 1UL)
        val b = uniffi.insider_core.Comment("2", "b", "two", 1UL, 2UL)
        assertEquals(listOf(a, b), mergeComments(listOf(a), listOf(a, b)))
        // Identical text without ids is never merged away.
        val x = uniffi.insider_core.Comment(null, "c", "same", 0UL, 3UL)
        assertEquals(listOf(x, x), mergeComments(listOf(x), listOf(x)))
    }
}
