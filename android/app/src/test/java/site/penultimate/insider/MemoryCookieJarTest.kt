package site.penultimate.insider

import okhttp3.Cookie
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Test

class MemoryCookieJarTest {
    private val home = "https://www.instagram.com/".toHttpUrl()
    private val reel = "https://www.instagram.com/reel/X/".toHttpUrl()

    @Test fun sendsStoredCookieToLaterRequests() {
        val jar = MemoryCookieJar()
        jar.saveFromResponse(home, listOf(Cookie.parse(home, "csrftoken=abc; Path=/; Max-Age=3600")!!))
        assertEquals(listOf("abc"), jar.loadForRequest(reel).map { it.value })
        assertEquals(emptyList<Cookie>(), jar.loadForRequest("https://example.com/".toHttpUrl()))
    }

    @Test fun newValueReplacesOldAndExpiredDeletes() {
        val jar = MemoryCookieJar()
        jar.saveFromResponse(home, listOf(Cookie.parse(home, "csrftoken=a; Path=/; Max-Age=3600")!!))
        jar.saveFromResponse(home, listOf(Cookie.parse(home, "csrftoken=b; Path=/; Max-Age=3600")!!))
        assertEquals(listOf("b"), jar.loadForRequest(reel).map { it.value })
        jar.saveFromResponse(home, listOf(Cookie.parse(home, "csrftoken=; Path=/; Max-Age=0")!!))
        assertEquals(emptyList<Cookie>(), jar.loadForRequest(reel))
    }
}
