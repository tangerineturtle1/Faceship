# FaceShip on Android

The game and an app to start it from, for 64-bit ARM devices with Android 13 or newer: handhelds
with controls of their own (the port was made on an AYN Thor) and phones, on their touch screen or
with a gamepad. The port is Brian Jr's work
([FaceShip-Android](https://github.com/BrianJr03/FaceShip-Android)), taken into this repository; it
is under the same licence as the rest (GPL-3.0).

The app's screens are the launcher's own, the same program as on Windows, Linux and macOS, laid out
for a small screen and for fingers: everything on them is drawn from your copy of the game.

[Download the 1.1.5 Android app](https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-v1.1.5-android-arm64.apk) · [Checksums](https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/SHA256SUMS.txt) · [Desktop setup downloads](https://github.com/tangerineturtle1/Faceship/releases/tag/v1.1.5)

The Android port was first included in 1.1.4. Version 1.1.5 uses the same release signing certificate.
The shared APK passed its build, signature and alignment checks. The revised launcher and touch controls
still need testing on a physical device. Android does not support path tracing, upscaler kits or VR.

## Playing on the touch screen

While no gamepad is connected or played on, the Wii Remote's and Nunchuk's buttons are on the screen,
over the picture and beside it (a finger on the screen brings them back, even with a gamepad):

- the stick at the lower left, and above it the + Control Pad, which turns the camera;
- **A** at the lower right, with **B**, **Z**, **C** and the shake (a spin) around it. A thumb between two of
  them presses both: Z and A for a long jump, A and B at the title screen;
- **+** and **−** at the upper right, and at the upper left the Home button, which opens the settings
  menu. So does Android's Back.

The pointer goes where you touch the picture. A tap shoots a Star Bit there, or chooses what you
touched in a menu; a finger drawn along picks up Star Bits without shooting any.

**Settings, Controls, Touch screen** changes how large they are and how well they are seen, keeps them
there, or takes them away.

## Compatibility in 1.1.5

Gameplay needs Vulkan 1.3. The OpenGL ES requirement in the app manifest does not enable an OpenGL game renderer.
The single-source blend fallback is intended for devices without dual-source blending,
including some Mali devices. Startup and transparency still need testing on hardware.
The published 1.1.5 APK requires a desktop-built bundle. The on-device builder is in the development branch.

## Build on the phone

Use the **FaceShip Builder** preview or a shared APK built from this branch on a 64-bit ARM phone running Android 13 or newer with Vulkan 1.3. The test version has a separate app ID and keeps its own data. Keep your original installation and saves.

1. Choose **Build from Disc Image** on first launch or under **Game Files**.
2. Select your own supported ISO, WBFS, WIA or RVZ. Follow the existing import prompts. Allow room for the extracted game, the compiled program, controller prompts and any previous installation during replacement.
3. Keep the app open until the build finishes. Choose **Play**. Rebuild with the same menu to replace the installed game. Saves live separately.

The APK provides an ARM64 runtime and compiler. The compiler translates the complete executable text of the player's game to portable instructions on the phone. It checks the program and region against the four supported disc revisions. It prepares HD controller prompts even with the optional full pack off. The resulting program stays in the app's extracted game folder, under `sys/faceship.fbc`. A computer, Rust SDK and cloud build service are unnecessary for this path.

On launch the runtime validates the instructions against the disc program before using them. It can rebuild missing or stale instructions in memory. This path uses portable bytecode and native host hooks. It does not produce a standalone APK or native Rust game library. Performance on physical phones is still unverified.

### Desktop bundle option

For the published [1.1.5 APK](https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-v1.1.5-android-arm64.apk), use the computer-built zip below. The builder can also import these native bundles. A new phone build takes precedence over an earlier import, and a fresh bundle can replace it. Keep all builds from your disc private.

The app does not update itself: install a newer one over it, and your saves, settings and mods stay.
Uninstalling it deletes them, since they are in the app's own folder. Its ID is `io.github.tangerineturtle1.faceship`;
Brian Jr's own app has another, so the two go side by side and share nothing.

### The zip, from your game

Works on Windows, Linux and macOS. The computer needs:

- FaceShip, set up from your copy of the game (by the setup program, or built in a checkout);
- Android's NDK, version 28 or newer: "NDK (Side by side)" in Android Studio's SDK Manager, or
  [on its own](https://developer.android.com/ndk/downloads) with `ANDROID_NDK_HOME` set to its folder.

Where the setup program made your copy, the same program makes the zip too, in a terminal. On
Windows, in PowerShell:

```powershell
Start-Process -Wait -NoNewWindow "$HOME\Downloads\FaceShip-Setup-v1.1.5-windows-x64.exe" "android"
```

What is to follow `android` goes inside its quotes there: `"android --hd"`. If FaceShip was updated
from its launcher, that program is not in your Downloads: get it from the Releases page first (nothing
has to be set up again).

On Linux: `~/Downloads/FaceShip-Setup-v1.1.5-linux-x86_64.AppImage android`. On a Mac, with the zip
unpacked: `"$HOME/Downloads/FaceShip Setup.app/Contents/MacOS/faceship-setup" android`. In a checkout:

```
sb4 android
```

(`sb4` is `target/release/sb4`, or `cargo run --release -p sb4 --` before it.) With `--hd` after
`android` the zip has the HD texture pack too, if you built it.

It is made from the version of the game that FaceShip plays on the computer. For another that is in
FaceShip's folder too (see [Changing version](../docs/INSTALLING.md#the-games-versions)), name its folder:
`android extracted-SB4P01`. If FaceShip is not found, go to its folder first (`cd <folder>`).

It says what is missing, has rustup add Rust's libraries for Android where they are not there,
recompiles the game, builds it for Android and writes `faceship-game-<game ID>-c<n>.zip`
to `FaceShip-bundles` in your home folder; `--out` names another. `<n>` is the number the app and
the game's library have to agree on, so an app of a later version may ask for a new zip.

Copy the zip to the device (its Downloads folder will do) and pick it in the app with **Game Files,
Import Game Bundle**. It is 1.4 GB, about 2.6 GB with the HD pack, and the device needs that much room
twice while it is imported. After an update of FaceShip on the computer, make the zip again and import
it: the game's own changes come with it, and your saves stay.

Or, with Android's `adb` and the device on a cable: start the app once, put the zip in the app's own
folder, and choose Import Game Bundle, which then takes it without asking for a file and deletes it
once it is in:

```
adb push faceship-game-SB4E01-c2.zip /sdcard/Android/data/io.github.tangerineturtle1.faceship/files/import/
```

It is your copy of the game: keep it on your own devices.

Until there are game files the app has nothing to draw its screens from: it asks in Android's own
windows for one of the two.

### The app

**Build the shared APK on Linux or macOS** from the root of a clean checkout.

```sh
./android/build-apk.sh --test
```

Install Git, curl, tar, unzip, CMake, Ninja or Make, JDK 17, Rust via rustup and the Android
SDK with Platform 36, Build-Tools 36 and a recent side-by-side NDK (28 or newer).
The script uses the Gradle wrapper and adds the Rust target for Android. Git Bash on Windows
also needs [cargo-ndk](https://github.com/bbqsrc/cargo-ndk).

The default SDK locations are `~/Android/Sdk` on Linux and `~/Library/Android/sdk` on macOS.
Use `ANDROID_HOME` for another SDK location or `ANDROID_NDK_HOME` to choose a particular NDK.
Set `JAVA_HOME` if your default Java is older. The build downloads its dependencies on first use.

- `./android/build-apk.sh --check` checks the tools without downloading. Install the target first
  with `rustup target add aarch64-linux-android` if needed.
- `./android/build-apk.sh` builds and checks the APK. Add `--test` to run the Android unit tests too.
- Find `app-release.apk` in `android/app/build/outputs/apk/release/`. The script prints its SHA-256,
  checks for all seven native libraries and rejects the private game library and game artwork.

**Build from a browser, including on a phone.** In a GitHub checkout where you can run workflows,
open **Actions → ci → Run workflow**, choose the branch containing these changes, then select
`ubuntu-24.04`, `macos-15` or `both`. Download `android-shared-for-signing` (Linux) or
`android-shared-macos` (Mac) from the completed run and extract the APK. GitHub runs the build.
Keep your game files and signing credentials off the runner.

**Installation and signing.** A shared build offers the phone compiler and the [native bundle option](#the-zip-from-your-game). This build uses `-Pfaceship.shared=true`. It excludes the game's icon, disables
development extras and stops if your checkout contains `libmain.so`. Use a separate clean checkout
to keep a private build intact. For local signing, see `keystore.properties.example`.

Without a local signing configuration the APK uses a test key. A test APK cannot update the
official release. Use a spare device or emulator for testing. **Uninstalling the official app
deletes its local saves, settings and mods.** For regular play, use the official download above.

For a private build, `android/build-game.sh` and `android/make-icon.sh` use your own files.
Run the individual native build scripts and Gradle without the shared flag. Keep that APK private.
Use `-Pfaceship.dev=true` only when testing `scripts/check-mods.sh`, since other apps on the
device could pass launch options to that build.

## Graphics drivers

Qualcomm's own driver hangs on some of the game's shaders on the devices tried. **Game Files, Graphics
Driver** in the app takes another: Mesa's Turnip as a driver package, which `android/build-turnip.sh`
builds from Mesa's source (macOS and Linux). The app keeps it in its own folder and loads it for the
game alone, through [libadrenotools](https://github.com/bylaws/libadrenotools).

On an Adreno 7xx the app tells you this before the first Play, and when Qualcomm's driver stops the
game it names Graphics Driver. A driver of your own that crashes the game before its first picture is set aside:
the game then draws with the device's own, and Graphics Driver chooses yours again.

## What is where

| | |
|---|---|
| `../game/android` | The game as Android's library: a package of its own over the same `main.rs` |
| `../game/app/src/android.rs` | Where Android starts the game, and the number the app checks |
| `app/` | The app (Kotlin): the two activities, and what only Android can do: file pickers, the import, drivers, starting the game and hearing how it ended |
| `front/` | The launcher (`../launcher`) as the app's home screen: a library SDL starts, which talks to the app over JNI |
| `ndk.sh` | Finds the NDK for the build scripts |

`../tools/sb4/src/android.rs` is `sb4 android`. How it all works is in
[PLAN.md](../PLAN.md#android).

### Testing a preview alongside an installed release

After building the shared APK, run this in `android/` to package a separate test-signed app. Copy the regular APK elsewhere first if you need both files.

```sh
./gradlew -Pfaceship.shared=true -Pfaceship.preview=true :app:assembleRelease :app:test
sh scripts/check-shared-apk.sh app/build/outputs/apk/release/app-release.apk
```

The preview uses `io.github.tangerineturtle1.faceship.builder`. An official release must use the original application ID, the release signing configuration and an appropriate version code. Never upload a private bundle, extracted game, generated game crate, save or local signing configuration to CI.

### Checking portable execution from a desktop

From the checkout root, use a disposable copy of your own extracted game. The compiler refuses to overwrite an existing program.

```sh
cargo test -p sb4-interp --features phone --locked
cargo build --manifest-path android/engine/Cargo.toml --features desktop-test --bin phone-test --release --locked
android/engine/target/release/phone-test --build-phone /path/to/staging-copy
android/engine/target/release/phone-test --disc /path/to/staging-copy --settings /path/to/test/settings.toml --nand /path/to/test/nand --no-mods --headless --mute --timeout 35
```

Use an isolated settings file and save folder. Look for a verified instruction count and completed frames. A timed stop intentionally prints a diagnostic and exits with status 2. This verifies the portable execution path. Phone testing should additionally cover the file picker, cancellation, low storage, relaunch, controller prompts, touch controls and Vulkan presentation.
