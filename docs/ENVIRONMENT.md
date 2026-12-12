# Environment

Needs: rustup (stable), JDK 21, Android SDK (`ANDROID_HOME`), NDK 30.0.16248370, cargo-ndk, Docker (only once, for the Gradle wrapper).

```
rustup target add aarch64-linux-android x86_64-linux-android armv7-linux-androideabi
cargo install cargo-ndk
sdkmanager "ndk;30.0.16248370"
source scripts/env.sh
./scripts/build-android.sh      # .so per ABI + Kotlin bindings
cargo test --all
```

## Android app
- SDK packages: `platforms;android-37.2` (Compose needs compileSdk 37.1+), build-tools 36.
- The Gradle wrapper was generated once with Docker (`gradle:jdk21`); afterwards `cd android && ./gradlew assembleDebug` runs on the host. Run `./scripts/build-android.sh` first (native libs + Kotlin bindings).
- AGP 9.5.3, Gradle 9.9.4, Kotlin 2.5.0, Media3 1.11.1 (see `android/gradle/libs.versions.toml`).
