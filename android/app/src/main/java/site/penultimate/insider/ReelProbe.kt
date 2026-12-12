package site.penultimate.insider

import android.util.Log
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.dnsoverhttps.DnsOverHttps
import java.net.InetAddress
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import java.net.Inet4Address
import java.net.Inet6Address
import java.util.concurrent.TimeUnit

/**
 * Diagnostic for "Instagram answers the app with 429 but Firefox on the same phone works":
 * after a failed load, tries the reel page with different network/request variants and
 * logs each outcome (`adb logcat -s insider`). Nothing here affects the load result.
 */
internal object ReelProbe {
    private const val TAG = "insider"
    private const val DESKTOP_FF = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"
    private const val ANDROID_FF = "Mozilla/5.0 (Android 14; Mobile; rv:140.0) Gecko/140.0 Firefox/140.0"
    private const val ANDROID_CHROME = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 " +
        "(KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36"

    private class Variant(
        val name: String,
        val ua: String = DESKTOP_FF,
        val navHeaders: Boolean = true,
        val cookies: Boolean = false,
        val ip: Int? = null, // 4 or 6 to restrict the address family
        val http1: Boolean = false,
        val doh: String? = null, // "cloudflare" | "google" | "quad9": resolve like Firefox with DoH
    )

    private val variants = listOf(
        Variant("baseline desktop-UA"),
        Variant("IPv4 only", ip = 4),
        Variant("IPv6 only", ip = 6),
        Variant("android-firefox-UA", ua = ANDROID_FF),
        Variant("android-chrome-UA", ua = ANDROID_CHROME),
        Variant("android-firefox-UA IPv6", ua = ANDROID_FF, ip = 6),
        Variant("no nav headers", navHeaders = false),
        Variant("HTTP/1.1 only", http1 = true),
        Variant("with cookies", cookies = true),
        Variant("DoH cloudflare", doh = "cloudflare"),
        Variant("DoH google", doh = "google"),
        Variant("DoH quad9", doh = "quad9"),
        Variant("DoH cloudflare + android-firefox-UA", ua = ANDROID_FF, doh = "cloudflare"),
    )

    private fun dohResolver(name: String): Dns {
        val (url, hosts) = when (name) {
            "cloudflare" -> "https://cloudflare-dns.com/dns-query" to listOf("1.1.1.1", "1.0.0.1")
            "google" -> "https://dns.google/dns-query" to listOf("8.8.8.8", "8.8.4.4")
            else -> "https://dns.quad9.net/dns-query" to listOf("9.9.9.9", "149.112.112.112")
        }
        return DnsOverHttps.Builder()
            .client(OkHttpClient())
            .url(url.toHttpUrl())
            .bootstrapDnsHosts(hosts.map { InetAddress.getByName(it) })
            .includeIPv6(false)
            .build()
    }

    /** Blocking; run off the main thread. */
    fun run(url: String) {
        for (v in variants) {
            val line = try {
                val builder = OkHttpClient.Builder()
                    .connectTimeout(8, TimeUnit.SECONDS)
                    .callTimeout(15, TimeUnit.SECONDS)
                    .followRedirects(false) // report the first answer, not where it ends up
                if (v.cookies) builder.cookieJar(MemoryCookieJar())
                if (v.http1) builder.protocols(listOf(Protocol.HTTP_1_1))
                v.doh?.let { builder.dns(dohResolver(it)) }
                v.ip?.let { family ->
                    builder.dns(Dns { host ->
                        Dns.SYSTEM.lookup(host).filter { if (family == 4) it is Inet4Address else it is Inet6Address }
                            .also { if (it.isEmpty()) throw java.net.UnknownHostException("no IPv$family address") }
                    })
                }
                val client = builder.build()
                val req = Request.Builder().url(url).header("User-Agent", v.ua).apply {
                    header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
                    header("Accept-Language", "en-US,en;q=0.5")
                    if (v.navHeaders) {
                        header("Upgrade-Insecure-Requests", "1")
                        header("Sec-Fetch-Dest", "document")
                        header("Sec-Fetch-Mode", "navigate")
                        header("Sec-Fetch-Site", "none")
                        header("Sec-Fetch-User", "?1")
                    }
                }.build()
                if (v.cookies) client.newCall(Request.Builder().url("https://www.instagram.com/")
                    .header("User-Agent", v.ua).build()).execute().close()
                val resolved = runCatching {
                    (v.doh?.let { dohResolver(it) } ?: Dns.SYSTEM).lookup("www.instagram.com")
                        .joinToString { it.hostAddress ?: "?" }
                }.getOrElse { "lookup failed: ${it.message}" }
                client.newCall(req).execute().use { r ->
                    val body = r.body.string()
                    val hasMedia = body.contains("video_versions")
                    "ips=[$resolved] HTTP ${r.code} ${r.protocol} location=${r.header("location")?.substringBefore('?')} " +
                        "retry-after=${r.header("retry-after")} media=$hasMedia size=${body.length}"
                }
            } catch (e: Exception) {
                "error ${e::class.java.simpleName}: ${e.message}"
            }
            Log.w(TAG, "probe [${v.name}]: $line")
        }
        Log.w(TAG, "probe done")
    }
}
