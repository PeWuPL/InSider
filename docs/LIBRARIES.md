# Libraries (confirm versions when bumping)

| Purpose | Choice | Why |
|---|---|---|
| FFI | uniffi 0.33 | Kotlin bindings, async → suspend |
| HTTP | reqwest + rustls | no OpenSSL on Android |
| Async | tokio | |
| HTML/JSON | scraper, serde_json, regex | meta tags, embedded JSON |
| Errors | thiserror | |
| Android build | cargo-ndk | |
| Player | Media3 ExoPlayer + media3-ui-compose | |
| UI | Jetpack Compose, Material 3, Coil | |
| Runtime | JNA (aar) | required by UniFFI Kotlin |

Not chosen: hand-written JNI (`jni`, `robusta_jni`) — more boilerplate.
