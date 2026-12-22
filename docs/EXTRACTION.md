# Extraction

Instagram has no public reel API. Candidate unauthenticated strategies (each behind `trait Extractor`, tried in order, tested on saved fixtures):

1. `/reel/<code>/embed/captioned/` — parse embedded JSON.
2. Public page with link-preview UA — `og:video`, `og:image`, `og:description`.
3. yt-dlp's Instagram extractor as a *reference* for currently-working endpoints (port to Rust; not bundled).

Which one still works without login is **unverified** and must be tested live first. Expect breakage and rate limits.
Private or login-gated reels must fail with a clear error; the app does not bypass authentication.

**Legal:** automated access likely violates Instagram's Terms of Use. Personal use only; do not redistribute media.

## Chain and error mapping
`fetch_reel` (async, exported to Kotlin as `suspend`) normalizes the link, then runs `extract::chain::run_chain_traced` over `[PageExtractor, EmbedExtractor, OgExtractor]`. Each `Extractor` supplies its URL, User-Agent and a pure `parse(body, shortcode)`; the first success wins.

| HTTP status | Error |
|---|---|
| 2xx | body passed to `parse` (failure: `ParseFailed`) |
| redirect to `/accounts/login` | `LoginRequired` |
| 404 | `NotFound` |
| 401, 403 | `LoginRequired` |
| 429 | `RateLimited` |
| other / transport failure | `Network { message }` |

A removed, restricted or mistyped post answers HTTP 200 with Instagram's error page (`canonicalRouteName` `comet.igweb.PolarisErrorRoute`), sometimes after a redirect to the author's profile; the page extractor maps it to `NotFound` (seen live 2026-12-20). Unless a fallback still extracts the reel, `fetch_reel` then returns `NotFound` as is, without the per-extractor trace and whatever the fallbacks reported. A 404 status alone keeps the trace.

When every extractor fails, the most specific error is returned: `LoginRequired` > `RateLimited` > `NotFound` > `Network` > `ParseFailed`. The chain is tested offline with a fake `Fetcher`; one `#[ignore]`d test hits the network (`cargo test -- --ignored`).

TLS uses rustls with bundled `webpki-roots` (HTTP/2 with HTTP/1.1 fallback), not the platform verifier, which needs JNI/`ndk-context` on Android.

## Status (M3)
**Working (verified live 2026-12-12, logged out):** the public page `https://www.instagram.com/reel/<code>/` fetched with a desktop Firefox User-Agent plus browser navigation headers (`Accept`, `Sec-Fetch-*`, `Upgrade-Insecure-Requests`; gzip is enough). It embeds media JSON in `<script type="application/json" data-sjs>` blocks: `code`, `video_versions[{type,url}]`, `display_uri`, `caption.text`, `user.username`. This is `extract/page.rs` (`PageExtractor`), first in the chain. The video URL is a plain `.mp4` that downloads without cookies.

**Comments:** the same block holds `comments_connection{edges[{node{user.username,text,comment_like_count,created_at}}]}` (sibling of the media object, same `code`) and the media has `comment_count`. Only a first batch is embedded.

**Music:** media `clips_metadata` has `original_sound_info{original_audio_title,ig_artist.username}` (verified) and `music_info.music_asset_info{title,display_artist}` for licensed songs (unverified).

**Carousels (spike, 2026-12-12, logged out, `/p/DBJj88yP90V/`):** the page embeds the media in the same `xig_polaris_media.if_not_gated_logged_out` object with `media_type` 8, `product_type` `carousel_container` and `carousel_media[]`. Each child is `XIGPolarisImageMedia` (`media_type` 1) or `XIGPolarisVideoMedia` (`media_type` 2, with `video_versions`); both have `image_versions2.candidates[].url` (only `url`, no width/height; sizes are unknown, the first candidate is a full JPEG) and `display_uri`. All 8 slides were present (3 images + 5 videos). Image and video URLs download with a plain GET and no cookies; they carry an `oe=` expiry about 4.4 days ahead. The sample has no music: post-level `seo_original_audio` is null and each video's `clips_metadata` is null. Second sample, `/p/DBO8V2yx4vS/` (an Instagram @creators post announcing photos and carousels with music, so it is meant to show the feature): 5 slides (1 video, 4 images), no music data anywhere in the logged-out page. Post-level `seo_original_audio` is null, the video's `clips_metadata` is null, and `music_info`, `music_asset_info`, `progressive_download_url`, `audio_cluster_id` and `display_artist` do not occur in the page. The only `music` strings are UI code. So **the logged-out page does not expose the song of a photo/carousel post** (checked on one post that has one; other posts are not ruled out). Song info and audio for slideshows would need a login-only source, which the app does not use.

**Implemented** (verified live 2026-12-22 on `/p/DhP7sh0FpUq/`, 14 photos, also through the `/reel/` URL the chain uses): `find_photos` in `extract/page.rs`. The post's code also occurs on a wrapper and in the author's timeline (`polaris_ordered_timeline_connection`), both without image candidates, so an object counts only with an exact `code` and at least one slide.

Third sample, `/p/DgtcDprF1ep/` (reported to have music): the logged-out page serves it as a single image (`media_type` 1, `product_type` feed, no `carousel_media`, 0 likes shown) with `seo_original_audio` null and no music field. `/p/<code>/embed/` and `/embed/captioned/` return 200 but contain no media or audio data, and a mobile Chrome User-Agent gets the same page as desktop. Instagram's private mobile API (`i.instagram.com/api/v1/media/<id>/info/`, anonymous, app-style User-Agent and `X-IG-App-ID`) was tried once on 2026-12-12 and answered **403 `login_required`**. So the song of photo posts is not available without a login; the app does not log in, so slideshows ship silent.

**More comments (request and response captured from a desktop browser by the user; verified live 2026-12-20, logged out):** the page's `comments_connection.page_info` has `end_cursor` (a JSON string) and `has_next_page`. The logged-out web client loads more with a POST to `https://www.instagram.com/api/graphql`, form fields `doc_id=29066632289630283`, `fb_api_req_friendly_name=PolarisLoggedOutDesktopWWWPostCommentsPaginationQuery`, `variables={"after":<end_cursor>,"first":10..24,"media_id":<media pk>}`, `server_timestamps=true`, `lsd`, `av=0`, `__user=0`, `__a=1`, `__comet_req=7`, `fb_api_caller_class=RelayModern`. The response has `data.xig_polaris_media.comments_connection` in the same shape as the embedded one, with a new `end_cursor`. `extract/comments.rs` follows instaloader's `doc_id_graphql_query(web_api=True)`: tokens (`lsd`; csrf) come from the start page loaded in the same cookie session, headers `x-csrftoken`, `x-fb-lsd`, `sec-fetch-*`, `referer`. doc ids change with Instagram's deployments, so this will break. Live check: `cargo test -p insider-core live_more_comments -- --ignored`.

**Instaloader** (https://github.com/instaloader/instaloader): its `Post.get_comments()` refuses to run logged out (it raises `LoginRequiredException`); its fallback uses the private iPhone endpoint `api/v1/media/<id>/comments/`, also with a session. Only its `doc_id_graphql_query(web_api=True)` helper is what the browser does logged out, and that is what we use. Its source has no music or audio handling at all (checked `structures.py`, `instaloader.py`, `instaloadercontext.py`), so it cannot fetch the audio of carousels either.

**Not working:** with other User-Agents (Android Chrome, link-preview crawler) both the embed page and the reel page returned a generic JS shell with no media data; `og:video` is absent even when `og:*` tags exist. `embed.rs` and `og.rs` are kept as fallbacks but their fixtures are reconstructed and unverified.

Live check: `cargo test -p insider-core live_page -- --ignored --nocapture`. Fixtures for the page extractor are hand-made with invented data in the real shape.

**Anonymous cookies:** `fetch_reel` first GETs `https://www.instagram.com/` (cookie jar enabled) so Instagram sets its anonymous `csrftoken`, like a browser visit; some networks answer cookie-less clients with 429 + a login redirect. No login or session is used.

## TikTok
**Verified live (2026-12-21, logged out, one public video):**
- `https://www.tiktok.com/@<user>/video/<id>` with the desktop Firefox User-Agent embeds `<script id="__UNIVERSAL_DATA_FOR_REHYDRATION__">`; the item is at `__DEFAULT_SCOPE__["webapp.video-detail"].itemInfo.itemStruct` (`desc`, `author.uniqueId`, `music{title,authorName,original}`, `stats.commentCount`, `video{playAddr,originCover,cover,codecType,bitrateInfo[]}`). The username in the path is not checked (`@_` works).
- A missing video answers 200 with `statusCode` 10204. 10216 and 10222 are treated as private (**not seen live**).
- `playAddr` answers 403 unless the request has the `tt_chain_token` cookie the page set **and** a `Referer` on tiktok.com. The User-Agent does not matter. So `ReelInfo.video_headers` carries both to the player.
- `video.duration` is whole seconds (58 for a 58.567 s file), so the duration check is skipped.
- Comments: `GET /api/comment/list/?aid=1988&aweme_id=<id>&count=20&cursor=<n>` answers without a signature or cookies (`comments[]{cid,text,digg_count,create_time,user.unique_id}`, `has_more`, `cursor`). The sample returned 7 of 12 (the count includes replies). **Pages after the first are not verified** (the sample has one). Replies are out of scope.

**Encoded ids (seen 2026-12-21):** links from the mobile share page can carry an encoded id in the path (`/video/e1mnw…`) and the numeric one in `share_item_id`. The page for the encoded form answers `statusCode` 100002, so the app takes the id from `share_item_id`, the only query value it reads. Without that parameter such a link is rejected.

**Not verified:** share links (`vm.`, `vt.`, `/t/`) with a real code; they are expected to redirect to the video page, and an unknown code ends on the home page (reported as not found).

**Not supported:** photo slideshows (`/photo/`, `imagePost`), private videos, anything needing a login. If TikTok starts requiring signed requests or a captcha, extraction fails; the app does not work around it. Automated access likely violates TikTok's Terms of Service: personal use only.

Live check: `cargo test -p insider-core live_tiktok -- --ignored --nocapture`.
