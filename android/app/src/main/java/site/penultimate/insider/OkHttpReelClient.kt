package site.penultimate.insider

import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import uniffi.insider_core.HttpClient
import uniffi.insider_core.HttpReply
import uniffi.insider_core.RangeReply
import uniffi.insider_core.ReelException
import java.io.IOException
import java.util.concurrent.TimeUnit

/**
 * HTTP transport for the Rust core. Instagram answers Rust's rustls client with 429 and a
 * login redirect on some networks, while the platform TLS/HTTP2 stack gets through, so all
 * requests go through OkHttp. Calls block; Rust runs them on a blocking thread.
 */
class OkHttpReelClient(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .cookieJar(MemoryCookieJar())
        .connectTimeout(10, TimeUnit.SECONDS)
        .callTimeout(30, TimeUnit.SECONDS)
        .build(),
) : HttpClient {

    override fun get(url: String, userAgent: String): HttpReply =
        execute(navigation(url, userAgent).build()) { resp ->
            HttpReply(
                status = resp.code.toUShort(),
                finalUrl = resp.request.url.toString(),
                // Error bodies are not needed.
                body = if (resp.isSuccessful) resp.body.string() else "",
            )
        }

    override fun getRange(url: String, start: ULong, len: ULong): RangeReply =
        execute(
            Request.Builder().url(url)
                .header("Range", "bytes=$start-${start + len - 1UL}")
                .header("Accept-Encoding", "identity")
                .build(),
        ) { resp ->
            val body = if (resp.isSuccessful) {
                // A server ignoring Range sends the whole file: read only the prefix.
                val source = resp.body.source()
                source.request(len.toLong())
                source.readByteArray(minOf(len.toLong(), source.buffer.size))
            } else {
                ByteArray(0)
            }
            RangeReply(status = resp.code.toUShort(), body = body)
        }

    private fun navigation(url: String, userAgent: String) = Request.Builder().url(url)
        .header("User-Agent", userAgent)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.5")
        .header("Upgrade-Insecure-Requests", "1")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "none")
        .header("Sec-Fetch-User", "?1")

    private fun <T> execute(request: Request, read: (okhttp3.Response) -> T): T = try {
        client.newCall(request).execute().use(read)
    } catch (e: IOException) {
        throw ReelException.Network(e.message ?: e::class.java.simpleName)
    }
}

/** Keeps cookies (Instagram's anonymous csrftoken) for the app's lifetime; never persisted. */
internal class MemoryCookieJar : CookieJar {
    private val cookies = mutableListOf<Cookie>()

    @Synchronized
    override fun saveFromResponse(url: HttpUrl, cookies: List<Cookie>) {
        val now = System.currentTimeMillis()
        // Replace same name/domain/path; an expired Set-Cookie deletes it.
        this.cookies.removeAll { old ->
            cookies.any { it.name == old.name && it.domain == old.domain && it.path == old.path }
        }
        this.cookies.addAll(cookies.filter { it.expiresAt > now })
    }

    @Synchronized
    override fun loadForRequest(url: HttpUrl): List<Cookie> {
        val now = System.currentTimeMillis()
        cookies.removeAll { it.expiresAt <= now }
        return cookies.filter { it.matches(url) }
    }
}
