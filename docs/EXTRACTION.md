# Extraction

Instagram has no public reel API. Candidate unauthenticated strategies (each behind `trait Extractor`, tried in order, tested on saved fixtures):

1. `/reel/<code>/embed/captioned/` — parse embedded JSON.
2. Public page with link-preview UA — `og:video`, `og:image`, `og:description`.
3. yt-dlp's Instagram extractor as a *reference* for currently-working endpoints (port to Rust; not bundled).

Which one still works without login is **unverified** and must be tested live first. Expect breakage and rate limits.
Private or login-gated reels must fail with a clear error; the app does not bypass authentication.

**Legal:** automated access likely violates Instagram's Terms of Use. Personal use only; do not redistribute media.

## Chain and error mapping
`fetch_reel` (async, exported to Kotlin as `suspend`) normalizes the link, then runs `extract::chain::run_chain` over `[EmbedExtractor, OgExtractor]`. Each `Extractor` supplies its URL, User-Agent and a pure `parse(body, shortcode)`; the first success wins.

| HTTP status | Error |
|---|---|
| 2xx | body passed to `parse` (failure: `ParseFailed`) |
| redirect to `/accounts/login` | `LoginRequired` |
| 404 | `NotFound` |
| 401, 403 | `LoginRequired` |
| 429 | `RateLimited` |
| other / transport failure | `Network { message }` |

When every extractor fails, the most specific error is returned: `LoginRequired` > `RateLimited` > `NotFound` > `Network` > `ParseFailed`. The chain is tested offline with a fake `Fetcher`; one `#[ignore]`d test hits the network (`cargo test -- --ignored`).

TLS uses rustls with bundled `webpki-roots` (HTTP/1.1 only), not the platform verifier, which needs JNI/`ndk-context` on Android.

## Status (M3)
Both parsers (`extract/embed.rs`, `extract/og.rs`) are wired into the chain and tested on **reconstructed** fixtures. A live probe on 2026-12-12 with made-up shortcodes returned HTTP 200 with a ~600 KB generic "Instagram" JS app shell: no `og:*` tags, no `shortcode_media`. That does not show whether a real public reel serves usable data. Next step: capture real pages for a known public reel, replace the fixtures, and adjust the parsers.
