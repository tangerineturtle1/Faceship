#!/bin/sh
# Builds the launcher and the generic on-device game runtime for arm64
# Android, and puts it in the app, building libarchive for it first when needed
# (build-libarchive.sh). Needs CMake and the Android NDK (see ndk.sh). Git Bash also uses cargo-ndk.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/ndk.sh"
sh "$HERE/build-libarchive.sh" android
cd "$HERE/front"
# Neither manifest refers to game/code. Share common dependencies between both builds.
export CARGO_TARGET_DIR="$HERE/front/target"
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) cargo ndk -t arm64-v8a --platform 31 build --release --locked
    cargo ndk -t arm64-v8a --platform 31 build --release --locked --manifest-path ../engine/Cargo.toml --lib ;;
  *)
    # Use the NDK's host compiler wrappers on both Linux and macOS. Cargo's
    # encoded form keeps the path a single argument even with spaces.
    export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android31-clang"
    export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android31-clang++"
    export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
    export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s\037%s' "--remap-path-prefix=$(cd ../.. && pwd)=FaceShip" -C link-arg=-Wl,-z,max-page-size=16384)"
    cargo build --release --locked --target aarch64-linux-android
    cargo build --release --locked --target aarch64-linux-android --manifest-path ../engine/Cargo.toml --lib ;;
esac
mkdir -p "$HERE/app/src/main/jniLibs/arm64-v8a"
cp target/aarch64-linux-android/release/libfaceship_front.so "$HERE/app/src/main/jniLibs/arm64-v8a/"
cp target/aarch64-linux-android/release/libfaceship_engine.so "$HERE/app/src/main/jniLibs/arm64-v8a/"
echo "libfaceship_front.so and libfaceship_engine.so in app/src/main/jniLibs/arm64-v8a"
