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
            ReelException.DurationMismatch(10_000UL, 3_000UL),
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
        assertEquals("Showing 8 of 120 comments", commentsSummary(8, 120))
    }
}
