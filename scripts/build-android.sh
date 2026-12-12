#!/usr/bin/env bash
# Builds libinsider_core.so for Android ABIs and generates Kotlin bindings.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/env.sh
OUT=android/app/src/main/jniLibs
cargo ndk -t arm64-v8a -t x86_64 -t armeabi-v7a -o "$OUT" build --release -p insider-core
cargo build -p insider-core
LIB=target/debug/libinsider_core.so
cargo run -p uniffi-bindgen -- generate --library "$LIB" --language kotlin --out-dir android/app/src/main/java/generated
