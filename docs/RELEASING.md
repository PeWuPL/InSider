# Releases (debug and production)

## Versions
`scripts/version.sh` computes the version from git history (Conventional Commits). The commit that added the file is 0.1.0; each later non-merge commit bumps: breaking (`type!:` or a `BREAKING CHANGE:` footer) → major, `feat` → minor, anything else → patch. `versionCode` is `git rev-list --count HEAD`. Both need full history (CI uses `fetch-depth: 0`). Do not rename the script. `APP_VERSION` in the env overrides the version.

## Debug APK
Job `android` in `.github/workflows/ci.yml`. On push to `development`/`production` it uploads `insider-debug-apk-<sha>` (14 days). PRs build it too, as a check, with a throwaway key.
To keep one signing key across builds (so testers can update in place), set the secret `DEBUG_KEYSTORE_BASE64`:
`base64 -w0 ~/keys/debug.keystore` (standard Android debug key: alias `androiddebugkey`, password `android`). Debug key only, never for releases.

## Production release
Job `android-release`: only on push to `production` (or manual run on it). It builds a signed APK, uploads `insider-release-apk-<sha>` (90 days) and creates the GitHub Release `v<version>` with `insider-<version>.apk`; a re-run replaces the file. It fails if the keystore secret is missing instead of building an unsigned APK.

Secrets (repository settings → Secrets and variables → Actions):
`RELEASE_KEYSTORE_BASE64`, `RELEASE_KEYSTORE_PASSWORD`, `RELEASE_KEY_ALIAS`, `RELEASE_KEY_PASSWORD`.

Create the key once (a different key from the debug one; never commit it, `*.jks` and `*.keystore` are git-ignored):
```bash
keytool -genkeypair -keystore ~/keys/insider-release.jks -storetype JKS -alias insider \
  -keyalg RSA -keysize 2048 -validity 10000
base64 -w0 ~/keys/insider-release.jks   # RELEASE_KEYSTORE_BASE64
```
**Back the key up**: if it is lost, installed apps can no longer be updated.

`android/app/build.gradle.kts` reads the same values from the env (`RELEASE_KEYSTORE_PATH`, `RELEASE_KEYSTORE_PASSWORD`, `RELEASE_KEY_ALIAS`, `RELEASE_KEY_PASSWORD`; plus `APP_VERSION_NAME`/`APP_VERSION_CODE`), so a local signed build is:
```bash
./scripts/build-android.sh
cd android && RELEASE_KEYSTORE_PATH=~/keys/insider-release.jks RELEASE_KEYSTORE_PASSWORD=… \
  RELEASE_KEY_ALIAS=insider RELEASE_KEY_PASSWORD=… ./gradlew assembleRelease
```
Without `RELEASE_KEYSTORE_PATH`, `assembleRelease` produces an unsigned APK.
