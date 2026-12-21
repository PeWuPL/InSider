# Planned features (design notes)

## Open links in InSider
- `MainActivity` intent-filters: `ACTION_VIEW` for `https` on `instagram.com` / `www.instagram.com`, paths `/reel/`, `/reels/`, `/p/` and profile-scoped `/<user>/reel/`, `/<user>/p/`; plus `ACTION_SEND` `text/plain` for the share sheet.
- Android cannot verify Instagram's domain, so links do not open InSider automatically. The user enables it under App info → Open by default → Add links (Android 12+). If the Instagram app is installed it also claims these links.
- Fallback: a "paste link" button reading the clipboard.

- Links from other apps (VIEW / share sheet) show a black screen with a throbber (`UiState.Opening`) while the reel loads, never the home screen. If loading fails, the home screen appears with the error.

## TikTok (done)
- Public videos play like reels: author, caption, sound, comments (with "Load more"), Save and collections, Share of the canonical link.
- Links: `tiktok.com/@user/video/<id>` (also `m.`), and share links `vm.`/`vt.tiktok.com/<code>`, `tiktok.com/t/<code>`, which are resolved when loaded. Links with an encoded id in the path are accepted when `share_item_id` names the video. The TikTok app, if installed, also claims these links.
- Stored under the key `tt:<id>` in the same `reel` table, so collections mix both sites.
- Photo slideshows and private videos are not supported. Details: [EXTRACTION.md](EXTRACTION.md).

## Link cleaning
- `extract_reel_link(text)` finds the first reel link in free text (a shared message, the clipboard) and runs it through `normalize_url(input)`, the single entry point for every link (intent, share, clipboard, import). `fetch_reel` only receives its output.
- It validates the host and shortcode and rebuilds `https://www.instagram.com/reel/<code>/` (TikTok links: see above). The whole query string and fragment are dropped (for TikTok, after reading `share_item_id` when the path id is encoded), so `si`, `igsh`, `igshid`, `utm_*` never reach the downloader and are never stored or exported.

## Storage
Rust owns the data (`rusqlite`, bundled); Kotlin passes the app files directory.
- `reel(shortcode PK, url, author, caption, thumbnail_url, saved_at, local_path NULL, local_thumbnail NULL)`
- `collection(id PK, name UNIQUE, created_at)`
- `collection_reel(collection_id, shortcode, added_at)` (many-to-many; a reel may be in no collection)
- Numbered migrations via `PRAGMA user_version`.
- CDN video URLs are not stored (they expire); they are re-resolved at play/download time.

## Collections
"Save" on the player opens a sheet with existing collections (checkboxes) and "New collection"; saving with none ticked keeps the reel in "All". The home screen lists saved reels (thumbnail, author, caption) with collection chips; rename and delete apply to the selected collection. Deleting a collection never deletes reels. Opening a saved reel re-resolves its video URL.

## Downloads (done)
- A "Download" action in the player and in the saved list's menu, for reels and TikToks. A WorkManager job calls Rust `download_reel(url, dir, progress)`, which resolves the link again right before downloading and streams to a `.part` file (renamed only when complete and really an MP4).
- Downloading saves the post too. Files live in the app's no-backup directory; removing the post or "Delete download" deletes them.
- A downloaded post plays from the file, also offline, with author and caption (opened from the saved list or a full link; TikTok share links need the network to be resolved). Comments and sound info are not stored; they appear when the post can be fetched again.
- Saved posts keep a local copy of the thumbnail (CDN links expire).
- The job is not a foreground service, so a file must arrive within 9 minutes. Files missing after a backup restore are treated as not downloaded.
- "Save to gallery" copies to `Movies/InSider` (Android 10+ only, so it needs no permission).
- Media files are not part of the export.

## Export / import (hex blob + secret key)
- Payload: versioned JSON `{version, reels, collections, memberships}`, metadata only.
- Encryption: XChaCha20-Poly1305. Container: `"INSD" | format version | salt | nonce | ciphertext+tag`, hex-encoded so it can be pasted into a note.
- Key: a generated random 256-bit key shown once, or a passphrase stretched with Argon2id (parameters in the header). Which comes first is open.
- Import decrypts and validates version/schema before touching the database; a wrong key or corrupted blob fails with a clear error and changes nothing. A successful import is one transaction, merged by shortcode (re-import is safe).
- Keys are zeroized and never logged. Ship test vectors with the first version.

## Comments (done)
- Read-only: a "Comments" action on the player opens a bottom sheet with the reel's top-level comments (author, text, likes, age).
- **Verified live (2026-12-12, logged out):** the reel page JSON has a `comments_connection` next to the media object, plus `comment_count`. It is a first batch only (a reel with 9 comments returned 8 usable ones); `page_info.has_next_page` was false. The next pages come from the pagination query. The sheet says "Showing N of M" when the list is partial. The app never logs in or bypasses authentication.
- `ReelInfo.comments` (`Comment{author, text, like_count, created_at}`) and `ReelInfo.comment_count` are filled by `PageExtractor`; the embed and OG extractors leave them empty. The action is hidden when the list is empty.
- Comments are fetched with the reel, not stored; they are not part of the export.
- "Load more comments" in the sheet fetches the next pages through the web client's logged-out GraphQL query (see EXTRACTION.md). Replies, posting and liking are out of scope.

## Music info (done)
- `ReelInfo.music` (`Music{title, artist, is_original}`) comes from the page's `clips_metadata`. A music-note button sits at the lower right of the player, beside the author/caption. It opens a sheet with the song and search links (YouTube, YouTube Music, Spotify; Instagram exposes no track id, so these are searches built from "artist title", opened only on tap).
- **Verified live:** original audio (`original_sound_info.original_audio_title`, `ig_artist.username`); the sheet then shows no links. **Unverified:** licensed songs, read from `music_info.music_asset_info{title,display_artist}` (Instagram API shape); confirm on a reel with a licensed song.

## Image slideshows with music (planned, M12)
A slideshow is a photo carousel post (`/p/<code>/`, `media_type` 8, `carousel_media[]`) with a song attached. `parse_shortcode` already accepts `/p/` links, but the extractor only looks for `video_versions`, so these links fail today.

**Spike result (EXTRACTION.md): slides are available logged out (item 1, and the URL part of 3, verified on two carousels). The song is not (item 2): a post announced as having music exposes no music field.** So the plan is: **slideshow without sound**, with the music button hidden for these posts. Audio playback and the song sheet for slideshows are blocked on a logged-out source being found; the sections below that mention audio apply only if one is.
1. Does the logged-out `/p/<code>/` page embed `carousel_media` with `image_versions2.candidates[].url` for every slide?
2. Where is the song: `clips_metadata.music_info` or a post-level music field? Is there a playable URL (`music_asset_info.progressive_download_url`), or title/artist only?
3. Are image and audio URLs plain and cookie-free like the reel `.mp4`, and how fast do they expire?
If there is no audio URL, play the slides silently with the song info and search links (the music button already covers that). Never log in or bypass authentication.

**Core model.** Extend `ReelInfo` with `slides: Vec<Slide{image_url, video_url: Option}>` and `audio_url: Option<String>`. A plain reel has no slides and keeps `video_url`; a slideshow sets `video_url` empty. `page.rs` gets a `find_carousel` next to `find_media`; the chain and error mapping do not change. Store and export keep metadata only (cover = first slide); CDN URLs are never stored (they expire).

**Player.**
- A `HorizontalPager` of slides (Coil `AsyncImage`; new dependency, uses the existing OkHttp) over the same black screen and action column, so Like, Save, Share, Comments and Music work unchanged.
- Audio plays in the existing ExoPlayer (one media item = the song, looped), so pause, volume, focus and the lifecycle rules are reused.
- Auto-advance: slide duration = clamp(song length / slides, 2 s, 5 s); the pager pauses with the audio; the user can swipe at any time and auto-advance resumes from there. After the last slide: replay from the first (same as finished video).
- The seek bar maps to total time and moves the pager; tap pauses and resumes.
- Mixed carousels (the sample has 3 images and 5 videos): out of scope at first; show video slides as their cover image. Their `video_versions` are plain mp4s, so playing them in the pager is a possible follow-up.

**Later milestones:** downloads (M7) save images and audio; export is unchanged.

**Tests.** Parser tests on a hand-made carousel fixture in the real shape (like `page_reel.html`); pure Kotlin tests for the slide timing and seek-to-slide mapping; one `#[ignore]`d live test.

## Crates / libraries to add when needed
`rusqlite` (bundled), `chacha20poly1305`, `argon2`, `hex`, `getrandom`, `zeroize`; Android: `androidx.work:work-runtime-ktx`.

## Verification
Round-trip, wrong-key, tamper (flipped bit) and re-import tests; shared link opens InSider on a device; downloaded reel plays in airplane mode.
