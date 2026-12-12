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

TLS uses rustls with bundled `webpki-roots` (HTTP/2 with HTTP/1.1 fallback), not the platform verifier, which needs JNI/`ndk-context` on Android.

## Status (M3)
**Working (verified live 2026-12-12, logged out):** the public page `https://www.instagram.com/reel/<code>/` fetched with a desktop Firefox User-Agent plus browser navigation headers (`Accept`, `Sec-Fetch-*`, `Upgrade-Insecure-Requests`; gzip is enough). It embeds media JSON in `<script type="application/json" data-sjs>` blocks: `code`, `video_versions[{type,url}]`, `display_uri`, `caption.text`, `user.username`. This is `extract/page.rs` (`PageExtractor`), first in the chain. The video URL is a plain `.mp4` that downloads without cookies.

**Comments:** the same block holds `comments_connection{edges[{node{user.username,text,comment_like_count,created_at}}]}` (sibling of the media object, same `code`) and the media has `comment_count`. Only a first batch is embedded.

**Music:** media `clips_metadata` has `original_sound_info{original_audio_title,ig_artist.username}` (verified) and `music_info.music_asset_info{title,display_artist}` for licensed songs (unverified).

**Not working:** with other User-Agents (Android Chrome, link-preview crawler) both the embed page and the reel page returned a generic JS shell with no media data; `og:video` is absent even when `og:*` tags exist. `embed.rs` and `og.rs` are kept as fallbacks but their fixtures are reconstructed and unverified.

Live check: `cargo test -p insider-core live_page -- --ignored --nocapture`. Fixtures for the page extractor are hand-made with invented data in the real shape.

**Anonymous cookies:** `fetch_reel` first GETs `https://www.instagram.com/` (cookie jar enabled) so Instagram sets its anonymous `csrftoken`, like a browser visit; some networks answer cookie-less clients with 429 + a login redirect. No login or session is used.
