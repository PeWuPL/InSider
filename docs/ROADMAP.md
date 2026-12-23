# Roadmap
1. Skeleton: Rust core stub, build scripts, CI (done)
2. Android Gradle project (Compose + Media3), stub playback (done)
3. Real extractor + fixtures (done; verified live against a public reel)
4. Player UI (done)
5. Link handling: open reel links in InSider, strip tracking params (`?si=`) (done; share-sheet check on a device pending)
6. Storage and collections: save a reel, collections, saved list on the home screen (done)
7. Downloads (done)
8. Encrypted export/import
9. Caching, error UX, hardening (release build, signing and README done)
10. Material 3 UI, i18n, settings (cross-cutting; start alongside 5–6)
11. Comments: read a reel's public comments in the player (done; first batch embedded in the page only)
12. Photo posts: swipe through carousels and single photos (done; no sound, the logged-out page does not expose it)

13. TikTok videos: playback, comments, saving (done; see FEATURES.md)

Details for 5–8, 11 and 12: [FEATURES.md](FEATURES.md). Releases: [RELEASING.md](RELEASING.md).
