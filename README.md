# InSider

Personal Android app that plays **public** Instagram reels, photo posts and TikTok videos without a login, pop-ups or their apps.
Rust core (fetch + parse) → UniFFI → Kotlin/Compose UI → Media3 ExoPlayer.

## Status
- Working: paste a reel link, InSider strips tracking params (`?si=`, `igsh`, `utm_*`), resolves the video through the Rust extractor chain, and plays it fullscreen with like, share and volume controls, a seek bar, author and caption. Played length is checked against the advertised one to catch cut-short or login-gated streams.
- Opening links: reel links tapped elsewhere and text shared to InSider open the reel. Android cannot verify instagram.com, so enable it once under App info → Open by default → Add links.
- Saved reels: save a reel (optionally into collections) from the player; the home screen lists them with collection filters. Links opened from other apps show a black screen with a throbber while they load.
- Instagram photo posts: swipe through carousels and single photos (no sound, no download).
- TikTok: paste, open or share a video link; playback, comments, sound info and saving work like reels.
- Downloads: keep a video on the device, play it offline, or copy it to the gallery (Android 10+).
- Planned: encrypted export/import. See the [Roadmap](docs/ROADMAP.md) and [planned features](docs/FEATURES.md).
- Only public videos work. Extraction relies on the sites' page markup and may break when it changes.

## Build
Needs Rust, JDK 21, the Android SDK/NDK and cargo-ndk (details in [Environment](docs/ENVIRONMENT.md)).

```bash
source scripts/env.sh
./scripts/build-android.sh          # native libs per ABI + Kotlin bindings
cargo test --all                    # Rust tests
cd android && ./gradlew assembleDebug
```

CI builds a debug APK on every push and PR; pushes to `production` publish a signed release ([Releasing](docs/RELEASING.md)).

## Docs
- [Architecture](docs/ARCHITECTURE.md) · [Environment](docs/ENVIRONMENT.md) · [Libraries](docs/LIBRARIES.md)
- [Extraction](docs/EXTRACTION.md) · [Roadmap](docs/ROADMAP.md) · [Features](docs/FEATURES.md)
- [Releasing](docs/RELEASING.md) · [Contributing](docs/CONTRIBUTING.md)
