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

## Photo posts (done, M12; without sound)
Instagram photo posts (`/p/<code>/`), a carousel or a single photo, open in the player as slides to swipe.
- `ReelInfo.slides` holds the image URLs in order and `video_url` is empty; a video has no slides. `page.rs` looks for photos (`find_photos`) before a video. CDN URLs expire and are never stored; saving keeps metadata and the cover.
- `PhotoPager` (Coil) replaces the video, with an "n / total" counter instead of the seek bar. Like, save, share and comments work as for reels; volume and download are hidden.
- **No sound:** the logged-out page does not name the song or link its audio (EXTRACTION.md). Without a song there is nothing to time an auto-advance by, so slides change only by swiping. Never log in or bypass authentication to get it.
- **Not done:** downloading photos (`download_reel` answers `Unsupported`), playing the videos of a mixed carousel (their cover is shown), TikTok photo posts.

## Crates / libraries to add when needed
`rusqlite` (bundled), `chacha20poly1305`, `argon2`, `hex`, `getrandom`, `zeroize`; Android: `androidx.work:work-runtime-ktx`.

## Verification
Round-trip, wrong-key, tamper (flipped bit) and re-import tests; shared link opens InSider on a device; downloaded reel plays in airplane mode.
