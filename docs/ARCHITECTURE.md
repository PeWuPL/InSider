# Architecture

Rust does networking and parsing; Kotlin does UI and playback (Media3 ExoPlayer gives hardware decoding, caching, Compose UI).

```
Compose UI ─▶ Kotlin (UniFFI bindings, JNA) ─▶ libinsider_core.so (Rust)
     │                                              └─ Extractor chain ─▶ instagram.com
     └─▶ Media3 ExoPlayer ◀── direct video URL
```

- `crates/insider-core`: `fetch_reel(url) -> ReelInfo`, typed `ReelError`; Instagram extractors behind a trait with a fallback chain, TikTok in `extract/tiktok.rs`.
- `crates/uniffi-bindgen`: generates Kotlin bindings from the built library.
- `android/`: Gradle project (:app) — see ROADMAP.
- `android/` UI: `PlayerViewModel` (load state, owns the player so it survives rotation) → `PlayerScreen` (link field, paste, loading/error, seek bar) → `ReelPlayer` (ExoPlayer + duration check).
- ABIs: arm64-v8a, x86_64, armeabi-v7a via cargo-ndk.
- UniFFI loads the library via JNA, which does not call `JNI_OnLoad`: avoid crates needing `ndk-context`.

## Data layer
`insider-core::Store` (`store.rs`, exported over UniFFI) owns `insider.db` in the app files dir; Kotlin opens it in `LibraryViewModel` and runs every call on `Dispatchers.IO`. Saved reels, collections and download state live in a SQLite database owned by `insider-core` (see [FEATURES.md](FEATURES.md)). Kotlin never touches the database directly; it calls exported Rust functions. All links go through `normalize_url` first.
