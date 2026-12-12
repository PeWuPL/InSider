# Planned features (design notes)

## Open links in InSider
- `MainActivity` intent-filters: `ACTION_VIEW` for `https` on `instagram.com` / `www.instagram.com`, paths `/reel/`, `/reels/`, `/p/` and profile-scoped `/<user>/reel/`, `/<user>/p/`; plus `ACTION_SEND` `text/plain` for the share sheet.
- Android cannot verify Instagram's domain, so links do not open InSider automatically. The user enables it under App info → Open by default → Add links (Android 12+). If the Instagram app is installed it also claims these links.
- Fallback: a "paste link" button reading the clipboard.

- Links from other apps (VIEW / share sheet) show a black screen with a throbber (`UiState.Opening`) while the reel loads, never the home screen. If loading fails, the home screen appears with the error.

## Link cleaning
- `extract_reel_link(text)` finds the first reel link in free text (a shared message, the clipboard) and runs it through `normalize_url(input)`, the single entry point for every link (intent, share, clipboard, import). `fetch_reel` only receives its output.
- It validates the host and shortcode and rebuilds `https://www.instagram.com/reel/<code>/`. The whole query string and fragment are dropped, so `si`, `igsh`, `igshid`, `utm_*` never reach the downloader and are never stored or exported.

## Storage
Rust owns the data (`rusqlite`, bundled); Kotlin passes the app files directory.
- `reel(shortcode PK, url, author, caption, thumbnail_url, saved_at, local_path NULL)`
- `collection(id PK, name UNIQUE, created_at)`
- `collection_reel(collection_id, shortcode, added_at)` (many-to-many; a reel may be in no collection)
- Numbered migrations via `PRAGMA user_version`.
- CDN video URLs are not stored (they expire); they are re-resolved at play/download time.

## Collections
"Save" on the player opens a sheet with existing collections (checkboxes) and "New collection"; saving with none ticked keeps the reel in "All". The home screen lists saved reels (thumbnail, author, caption) with collection chips; rename and delete apply to the selected collection. Deleting a collection never deletes reels. Opening a saved reel re-resolves its video URL.

## Downloads
- WorkManager job → Rust `download_reel(shortcode, dest, progress_callback)` (UniFFI callback interface, streaming `reqwest`).
- Re-resolve the video URL right before downloading.
- Stored in app-private storage; optional "Save to gallery" via MediaStore `Movies/InSider` (no permission on API 29+; minSdk is 26, so hide or fall back below 29).
- Downloaded reels play offline from `local_path`. Media files are not part of the export.

## Export / import (hex blob + secret key)
- Payload: versioned JSON `{version, reels, collections, memberships}`, metadata only.
- Encryption: XChaCha20-Poly1305. Container: `"INSD" | format version | salt | nonce | ciphertext+tag`, hex-encoded so it can be pasted into a note.
- Key: a generated random 256-bit key shown once, or a passphrase stretched with Argon2id (parameters in the header). Which comes first is open.
- Import decrypts and validates version/schema before touching the database; a wrong key or corrupted blob fails with a clear error and changes nothing. A successful import is one transaction, merged by shortcode (re-import is safe).
- Keys are zeroized and never logged. Ship test vectors with the first version.

## Comments
- Read-only: a "Comments" action on the player opens a bottom sheet with the reel's public comments (author, text, like count, time), newest or top first as Instagram returns them.
- **Feasibility is unverified.** The logged-out page JSON used by `PageExtractor` (see [EXTRACTION.md](EXTRACTION.md)) may contain no comments, or only a handful; full lists usually need a login or a GraphQL endpoint that is rate limited. Spike first: check live which source returns comments without login. If none does, ship what is available (e.g. the top few) or close the milestone as not feasible. The app never logs in or bypasses authentication.
- `ReelInfo` gains an optional `comments` list (`author`, `text`, `like_count`, `created_at`); the extractor fills it when the source has it, and the UI hides the action when it is empty.
- Comments are fetched with the reel, not stored; they are not part of the export.
- Posting, liking or replying is out of scope (needs a login).

## Crates / libraries to add when needed
`rusqlite` (bundled), `chacha20poly1305`, `argon2`, `hex`, `getrandom`, `zeroize`; Android: `androidx.work:work-runtime-ktx`.

## Verification
Round-trip, wrong-key, tamper (flipped bit) and re-import tests; shared link opens InSider on a device; downloaded reel plays in airplane mode.
