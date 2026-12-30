# Read by the build scripts (`. ndk.sh`), not run. Finds Android's NDK, the one ANDROID_NDK_HOME
# names or the newest in the SDK (ANDROID_HOME, or where Android Studio puts it), and sets NDK,
# NDK_BIN (its programs for this system) and ANDROID_NDK_HOME (for cargo-ndk); and GENERATOR, what
# CMake writes its build for: Ninja where it is installed (the SDK's CMake brings it), else make.
. "$HERE/sdk.sh"
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  version=$(newest_android_tool "$ANDROID_HOME/ndk" build/cmake/android.toolchain.cmake) || version=
  if [ -z "$version" ]; then
    echo "Install the Android NDK in $ANDROID_HOME/ndk or set ANDROID_NDK_HOME to its folder" >&2
    exit 1
  fi
  ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$version"
fi
export ANDROID_NDK_HOME
NDK=$ANDROID_NDK_HOME
NDK_BIN=$(ls -d "$NDK"/toolchains/llvm/prebuilt/*/bin 2>/dev/null | head -1)
if [ -z "$NDK_BIN" ]; then
  echo "$NDK holds no Android NDK" >&2
  exit 1
fi
if command -v ninja >/dev/null 2>&1; then GENERATOR=Ninja; else GENERATOR="Unix Makefiles"; fi
