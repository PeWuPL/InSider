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
