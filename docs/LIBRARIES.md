# Libraries (confirm versions when bumping)

| Purpose | Choice | Why |
|---|---|---|
| FFI | uniffi 0.33 | Kotlin bindings, async → suspend |
| HTTP | reqwest + rustls | no OpenSSL on Android |
| Async | tokio | |
| HTML/JSON | scraper, serde_json, regex | meta tags, embedded JSON |
| Errors | thiserror | |
| Database | rusqlite (bundled SQLite) | no system SQLite dependency, same version on every device |
| Android build | cargo-ndk | |
| Player | Media3 ExoPlayer + media3-ui-compose | |
| UI | Jetpack Compose, Material 3 | |
| Images | Coil 3 (compose + okhttp network) | saved-reel thumbnails |
| Background downloads | WorkManager (`work-runtime-ktx`) | survives leaving the screen, cancellable, reports progress |
| Runtime | JNA (aar) | required by UniFFI Kotlin |

Not chosen: hand-written JNI (`jni`, `robusta_jni`) — more boilerplate.
