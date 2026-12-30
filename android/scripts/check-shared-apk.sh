#!/bin/sh
# Fails when an APK holds anything from the game: libmain.so (game/code) or make-icon.sh's
# launcher icon and ship_hero. Resources are checked by name, since release builds shorten their
# paths in the APK (res/mipmap-hdpi/ic_launcher.png becomes something like res/_y.png).
# Usage: android/scripts/check-shared-apk.sh <apk>   (needs ANDROID_HOME or ANDROID_SDK_ROOT)
set -eu
APK=$1
. "$(dirname "$0")/../sdk.sh"
version=$(newest_android_tool "$ANDROID_HOME/build-tools" aapt2) || version=
if [ -z "$version" ]; then
  echo "Install Android SDK Build-Tools under $ANDROID_HOME/build-tools" >&2
  exit 2
fi
AAPT2="$ANDROID_HOME/build-tools/$version/aapt2"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

unzip -Z1 "$APK" > "$WORK/files.txt"
"$AAPT2" dump resources "$APK" > "$WORK/dump.txt"
awk '$1 == "resource" { print $3 }' "$WORK/dump.txt" > "$WORK/resources.txt"
if [ ! -s "$WORK/resources.txt" ]; then
  echo "aapt2 listed no resources in $APK" >&2
  exit 2
fi

FOUND=0
if grep -Ei '^lib/[^/]+/libmain\.so$|\.fbc$|(^|/)sys/main\.dol$' "$WORK/files.txt"; then
  FOUND=1
fi
if grep -E '^mipmap/ic_launcher|/ship_hero$' "$WORK/resources.txt"; then
  FOUND=1
fi
if [ "$FOUND" -ne 0 ]; then
  echo "The APK holds files made from the game (listed above)" >&2
  exit 1
fi
for lib in SDL3 faceship_front faceship_engine sb4_adrenotools hook_impl main_hook file_redirect_hook gsl_alloc_hook; do
  if ! grep -Fxq "lib/arm64-v8a/lib$lib.so" "$WORK/files.txt"; then
    echo "Missing arm64-v8a/lib$lib.so in $APK" >&2
    exit 1
  fi
done
echo "No game files in the APK. Native libraries:"
grep '^lib/' "$WORK/files.txt"
