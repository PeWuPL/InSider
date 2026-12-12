package site.penultimate.insider

import androidx.media3.common.C
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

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
        assertEquals("Something went wrong, try again.", messageFor(RuntimeException()))
    }

    @Test fun formatsTime() {
        assertEquals("0:00", formatTime(-5))
        assertEquals("1:05", formatTime(65_400))
    }
}
