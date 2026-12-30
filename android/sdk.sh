# Source this file to find the SDK and its versioned tools. BSD sort on older
# macOS releases has no -V. Sort only version components, never the SDK path.
case "$(uname -s)" in
  Darwin) SDK_DEFAULT="$HOME/Library/Android/sdk" ;;
  MINGW* | MSYS* | CYGWIN*) SDK_DEFAULT="$(cygpath "${LOCALAPPDATA:-$HOME/AppData/Local}")/Android/Sdk" ;;
  *) SDK_DEFAULT="$HOME/Android/Sdk" ;;
esac
export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$SDK_DEFAULT}}
newest_android_tool() (
  cd "$1" 2>/dev/null || exit 1
  for ver in [0-9]*; do
    { [ -f "$ver/$2" ] || [ -f "$ver/$2.exe" ]; } && printf '%s\n' "$ver"
  done | LC_ALL=C sort -t. -k1,1n -k2,2n -k3,3n -k4,4n | tail -n 1
)
