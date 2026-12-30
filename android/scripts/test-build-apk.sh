#!/bin/sh
# Exercise discovery and rejected builds offline, including paths with spaces.
set -eu
HERE=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
cd "$WORK"
mkdir -p tools "source tree/scripts" "source tree/app/src/main/jniLibs/arm64-v8a"
cp "$HERE/build-apk.sh" "$HERE/ndk.sh" "$HERE/sdk.sh" "source tree/"
cp "$HERE/scripts/check-shared-apk.sh" "source tree/scripts/"
export ANDROID_HOME="$WORK/tools/sdk 1.2"
export PATH="$WORK/tools:$PATH"
unset JAVA_HOME ANDROID_NDK_HOME ANDROID_SDK_ROOT
for tool in cargo java javac cmake git curl rustup unzip; do
  printf '#!/bin/sh\nexit 9\n' > "tools/$tool"
  chmod +x "tools/$tool"
done
printf '#!/bin/sh\necho javac 17.0.1\n' > tools/javac
printf '#!/bin/sh\necho aarch64-linux-android\n' > tools/rustup
printf '#!/bin/sh\ncat "$2"\n' > tools/unzip
for ver in 28.9.0 28.10.0; do
  ndk="$ANDROID_HOME/ndk/$ver"
  bin="$ndk/toolchains/llvm/prebuilt/host/bin"
  mkdir -p "$ndk/build/cmake" "$bin"
  touch "$ndk/build/cmake/android.toolchain.cmake" "$bin/aarch64-linux-android31-clang"
  chmod +x "$bin/aarch64-linux-android31-clang"
done
aapt="$ANDROID_HOME/build-tools/36.0.0/aapt2"
mkdir -p "$(dirname "$aapt")" "$ANDROID_HOME/build-tools/37.0.0" "$ANDROID_HOME/platforms/android-36"
touch "$ANDROID_HOME/platforms/android-36/android.jar"
printf '#!/bin/sh\necho "resource 0x1 mipmap/ic_faceship"\n' > "$aapt"
chmod +x "$aapt"
expect_failure() {
  if "$@" >"$WORK/unexpected" 2>&1; then
    echo "Unexpected success: $*" >&2
    exit 1
  fi
}
build="source tree/build-apk.sh"
check="source tree/scripts/check-shared-apk.sh"
sh "$build" --check > result
grep -Fq 'ndk/28.10.0' result
ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.9.0" sh "$build" --check > result
grep -Fq 'ndk/28.9.0' result
expect_failure sh "$build" --unknown
touch "source tree/app/src/main/jniLibs/arm64-v8a/libmain.so"
expect_failure sh "$build" --check
grep -Fq 'Private game library' "$WORK/unexpected"
for lib in SDL3 faceship_front faceship_engine sb4_adrenotools hook_impl main_hook file_redirect_hook gsl_alloc_hook; do
  echo "lib/arm64-v8a/lib$lib.so"
done > good
sh "$check" good >/dev/null
grep -v faceship_engine good > incomplete
expect_failure sh "$check" incomplete
for entry in assets/extracted/sys/main.dol assets/sys/faceship.fbc; do
    cp good leaked
    echo "$entry" >> leaked
    expect_failure sh "$check" leaked
done
grep -v faceship_front good > incomplete
expect_failure sh "$check" incomplete
cp good private
echo lib/arm64-v8a/libmain.so >> private
expect_failure sh "$check" private
printf '#!/bin/sh\necho "resource 0x2 drawable/ship_hero"\n' > "$aapt"
expect_failure sh "$check" good
printf '#!/bin/sh\necho "resource 0x1 mipmap/ic_faceship"\nexit 1\n' > "$aapt"
expect_failure sh "$check" good
echo "Android build checks passed"
