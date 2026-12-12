# Roadmap
1. Skeleton: Rust core stub, build scripts, CI (done)
2. Android Gradle project (Compose + Media3), stub playback (done)
3. Real extractor + fixtures (done; verified live against a public reel)
4. Player UI (in progress: link field, state handling, seek bar; needs on-device check)
5. Link handling: open reel links in InSider, strip tracking params (`?si=`)
6. Storage and collections (save reel to a collection)
7. Downloads
8. Encrypted export/import
9. Caching, error UX, hardening

Details for 5–8: [FEATURES.md](FEATURES.md). Releases: [RELEASING.md](RELEASING.md).
