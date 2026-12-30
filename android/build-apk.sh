#!/bin/sh
# A shared, arm64 APK, from a fresh checkout. No disc, private game library
# or signing key is needed. Run --check to test the tools without downloading.
set -eu
HERE=$(CDPATH='' cd "$(dirname "$0")" && pwd)
cd "$HERE"
fail() { echo "FaceShip: $*" >&2; exit 2; }
case "${1:-}" in
  --check|--test|'') ;;
  *) fail "usage: android/build-apk.sh [--check|--test]" ;;
esac
[ "$#" -le 1 ] || fail "usage: android/build-apk.sh [--check|--test]"
[ ! -e app/src/main/jniLibs/arm64-v8a/libmain.so ] || fail "Private game library present. Use a clean checkout for the shared APK."
if [ -n "${JAVA_HOME:-}" ]; then export PATH="$JAVA_HOME/bin:$PATH"; fi
for tool in git java javac cmake cargo rustup curl tar unzip; do
  command -v "$tool" >/dev/null || fail "install $tool first (see android/README.md)"
done
jdk=$(javac -version 2>&1 | awk '/^javac / {split($2, v, "."); print v[1]}')
[ "${jdk:-0}" -ge 17 ] || fail "Set JAVA_HOME to a JDK 17 installation"
. "$HERE/ndk.sh"
[ -f "$ANDROID_HOME/platforms/android-36/android.jar" ] || fail "Install Android SDK Platform 36 in $ANDROID_HOME"
version=$(newest_android_tool "$ANDROID_HOME/build-tools" aapt2) || version=
[ -n "$version" ] && [ "${version%%.*}" -ge 36 ] || fail "Install Android SDK Build-Tools 36 in $ANDROID_HOME"
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) command -v cargo-ndk >/dev/null || fail "Install cargo-ndk for Git Bash" ;;
  *) [ -x "$NDK_BIN/aarch64-linux-android31-clang" ] || fail "No Android arm64 compiler in $NDK_BIN" ;;
esac
echo "SDK $ANDROID_HOME, Build-Tools $version, NDK $NDK"
if [ "${1:-}" = --check ]; then
  rustup target list --installed | grep -qx aarch64-linux-android || fail "Run rustup target add aarch64-linux-android"
  exit 0
fi
rustup target add aarch64-linux-android
sh fetch-sdl.sh
sh build-front.sh
sh build-adrenotools.sh
if [ "${1:-}" = --test ]; then set -- :app:test; else set --; fi
sh gradlew --no-daemon -Pfaceship.shared=true :app:assembleRelease "$@"
APK="$HERE/app/build/outputs/apk/release/app-release.apk"
sh scripts/check-shared-apk.sh "$APK"
if command -v sha256sum >/dev/null 2>&1; then sha256sum "$APK"; else shasum -a 256 "$APK"; fi
