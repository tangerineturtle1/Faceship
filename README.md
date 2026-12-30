<h3 align="center"><a href="https://discord.gg/sQvGqyXDn9">FaceShip on Discord: discord.gg/sQvGqyXDn9</a></h3>

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="art/banner-tall.webp">
    <img src="art/banner-wide.webp" width="100%" alt="FaceShip. Super Mario Galaxy 2, recompiled for PC.">
  </picture>
</p>

<p align="center">
<a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-windows-x64.exe"><img src="art/get-windows.webp" width="400" alt="FaceShip setup for Windows"></a>
<a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-linux-x86_64.AppImage"><img src="art/get-linux.webp" width="400" alt="FaceShip setup for Linux"></a>
<a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-macos-arm64.zip"><img src="art/get-macos.webp" width="400" alt="FaceShip setup for macOS"></a>
<a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-v1.1.5-android-arm64.apk"><img src="art/get-android.webp" width="400" alt="FaceShip app for Android"></a>
</p>

<p align="center"><b>Version 1.1.5</b> · <a href="https://github.com/tangerineturtle1/Faceship/releases/tag/v1.1.5">Release notes and credits</a> · <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/SHA256SUMS.txt">SHA-256 checksums</a></p>

<p align="center">Steps for <a href="#windows">Windows</a>, <a href="#linux">Linux</a>, <a href="#macos">macOS</a> and <a href="#android">Android</a> are below.</p>

FaceShip is a static recompilation of Super Mario Galaxy 2, written in Rust. The PowerPC code in the game's executable is translated to Rust ahead of time and runs natively, with a Vulkan renderer and a launcher of its own. There is no emulator core, interpreter or JIT in it.

The setup program builds the game on your computer from your copy of the disc. Neither this repository nor the releases hold any game code or data.

**New in 1.1.5** — Save named mod loadouts, choose where to store mods and bind **Center Pointer** to a key or gamepad button. Try the **Low power** graphics preset on slower GPUs. [See the new settings](docs/PLAYING.md#trying-the-115-changes).

<p><img src="art/head-requirements.webp" width="100%" alt="Requirements"></p>

You need a copy of the game from North America (`SB4E01`), Europe (`SB4P01`), Japan (`SB4J01`) or Asia (`SB4W01`). The Korean version isn't supported yet. RVZ and WIA images work as they are, and so does an extracted game folder. ISO, WBFS and CISO images are encrypted, so setup will ask for the Wii's common key as well.

| | Windows | Linux (experimental) | macOS (experimental) |
|---|---|---|---|
| System | 10 or 11, x64 | x86-64, glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40, SteamOS) | Apple Silicon |
| GPU | Vulkan 1.3 | Vulkan 1.3 | Vulkan 1.3 through MoltenVK |

Plan for about 7 GB of disk space, or 12 GB if setup has to install Microsoft's C++ build tools too. The first install takes around 15 minutes on a recent PC.

<p><img src="art/head-install.webp" width="100%" alt="Installing"></p>

<p align="center"><img src="art/setup-window.webp" width="420" alt="The FaceShip setup window, with a North American copy of the game found and the Install button ready"></p>

### Windows

<table>
<tr><td width="70" align="center"><img src="art/n1.webp" width="44" alt="1"></td><td>Get <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-windows-x64.exe">FaceShip-Setup-v1.1.5-windows-x64.exe</a> and run it. The program is unsigned. You can compare its SHA-256 hash with the <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/SHA256SUMS.txt">published checksums</a> before opening it.</td></tr>
<tr><td width="70" align="center"><img src="art/n2.webp" width="44" alt="2"></td><td>Setup searches its own folder, Downloads, Desktop and Documents for your game. You can also pick it with <b>Choose disc image…</b>, or drop it on the window.</td></tr>
<tr><td width="70" align="center"><img src="art/n3.webp" width="44" alt="3"></td><td>Tick the extras you want: the HD texture pack, DLSS, FSR, XeSS, shortcuts, Steam.</td></tr>
<tr><td width="70" align="center"><img src="art/n4.webp" width="44" alt="4"></td><td>Hit <b>Install</b>. Rust and Microsoft&#39;s C++ build tools are installed if they&#39;re missing, and the build follows.</td></tr>
<tr><td width="70" align="center"><img src="art/n5.webp" width="44" alt="5"></td><td><b>Play</b> starts the launcher when it&#39;s finished.</td></tr>
</table>

### Linux

<table>
<tr><td width="70" align="center"><img src="art/n1.webp" width="44" alt="1"></td><td>Get <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-linux-x86_64.AppImage">FaceShip-Setup-v1.1.5-linux-x86_64.AppImage</a>. On a Steam Deck, do all of this in Desktop Mode.</td></tr>
<tr><td width="70" align="center"><img src="art/n2.webp" width="44" alt="2"></td><td>Make it executable in the file manager&#39;s Properties, or with <code>chmod +x</code>, and start it.</td></tr>
<tr><td width="70" align="center"><img src="art/n3.webp" width="44" alt="3"></td><td>The rest is the same window as on Windows. If there&#39;s no working C compiler or SDL 3, setup fetches its own copy into FaceShip&#39;s folder, which needs no password.</td></tr>
</table>

If you prefer to run without AppImage, get the [standalone Linux setup program](https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-linux-x86_64) and make it executable. On Steam Deck, use Desktop Mode for setup. The [native Steam shortcut](docs/INSTALLING.md#installing) is available for Game Mode library conflicts.

### macOS

<table>
<tr><td width="70" align="center"><img src="art/n1.webp" width="44" alt="1"></td><td>Get <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-Setup-v1.1.5-macos-arm64.zip">FaceShip-Setup-v1.1.5-macos-arm64.zip</a>, unzip it and start FaceShip Setup.</td></tr>
<tr><td width="70" align="center"><img src="art/n2.webp" width="44" alt="2"></td><td>The app is ad hoc signed and has no Apple notarization. If macOS blocks it, check the ZIP against the <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/SHA256SUMS.txt">published checksums</a> before allowing it in System Settings &gt; Privacy &amp; Security.</td></tr>
<tr><td width="70" align="center"><img src="art/n3.webp" width="44" alt="3"></td><td>Keep your game in Downloads, Desktop or Documents so setup can see it. If Apple&#39;s command line tools are missing, their installer opens in its own window.</td></tr>
</table>

The game has been run through most galaxies on an M5 Pro. The 1.1.5 setup app passed a [launch check and 143 setup tests on Apple Silicon](https://github.com/tangerineturtle1/Faceship/actions/runs/52593780763).

### Android

The Android app requires a 64-bit ARM device running Android 13 or newer and Vulkan 1.3 for gameplay. Prepare your game bundle on a computer. The updated app still needs testing on a physical Android device.

<table>
<tr><td width="70" align="center"><img src="art/n1.webp" width="44" alt="1"></td><td>Install <a href="https://github.com/tangerineturtle1/Faceship/releases/download/v1.1.5/FaceShip-v1.1.5-android-arm64.apk">FaceShip-v1.1.5-android-arm64.apk</a> on the device.</td></tr>
<tr><td width="70" align="center"><img src="art/n2.webp" width="44" alt="2"></td><td>On the computer, run the setup program from a terminal with the word <code>android</code>. This needs Android&#39;s NDK. The commands are in <a href="android/README.md">android/README.md</a>.</td></tr>
<tr><td width="70" align="center"><img src="art/n3.webp" width="44" alt="3"></td><td>Move the zip it makes to the device and load it under Game Files &gt; Import Game Bundle.</td></tr>
</table>

[Build the shared APK on Linux, macOS or GitHub Actions](android/README.md#the-app) with `./android/build-apk.sh --test`. Keep the game bundle on your own devices.

The Android port was begun by Brian Jr as [FaceShip-Android](https://github.com/BrianJr03/FaceShip-Android).

Copies installed with setup 1.1.2 or newer can update from the launcher (Home > Check for Updates). [docs/INSTALLING.md](docs/INSTALLING.md) has the long version of all this, along with switching game versions and installing through RecompLauncher.

<p><img src="art/head-features.webp" width="100%" alt="Features"></p>

All 250 missions and the eight world maps have been visited on Windows.

The view widens for 21:9, 32:9 or a custom aspect ratio instead of stretching. The game still ticks at 60 a second, with extra frames drawn in between, so it can run at whatever your monitor does. HDR is supported and can be calibrated in the settings. The optional HD texture pack is upscaled from your copy's textures on your own GPU.

**HD controller prompts** are prepared while the game compiles, even if you leave the full HD texture pack off. The launcher, settings and in-game prompts use your copy's fonts. The build covers Xbox, PlayStation, Switch, Steam, keyboard, mouse and supported VR inputs. Changing a binding or plugging in another controller needs no rebuild.

Run setup or `sb4 build` once to populate `hd/prompts`. If that cache is missing, labels are composed as needed. With the full pack enabled, the builder also keeps every font sheet, button and guidance card used by the prompts. Compatible older packs keep their existing copies when updated. For Android, rebuild and import your private game bundle to carry over the labels.

Path tracing covers the whole game on GPUs with Vulkan ray tracing. It isn't available on macOS, and on Linux our own denoiser hasn't been seen on a real GPU yet.

| | Windows | Linux | macOS |
|---|---|---|---|
| DLSS, Ray Reconstruction | yes | yes, x86-64 | no |
| FSR 3.1 | yes | yes | yes |
| FSR 4 | Radeon RX 6000 or newer | [Experimental with a compatible SDK 2.x kit](docs/BUILDING.md#linux-fidelityfx-kits) | no |
| XeSS, frame generation | yes | no | no |
| MetalFX | no | no | yes |
| VR (OpenXR) | yes | yes | no |

In VR you can play on a big screen in a virtual room, stand inside the game's world (Immersive), or see it through Mario's eyes with his gloves on your hands (First person).

The launcher can browse and install Riivolution mods from GameBanana. In **Mods**, save a set of enabled mods and their order as a loadout. On desktop, **Game Files** lets you choose the mods folder and game program. See [Playing FaceShip](docs/PLAYING.md) for controls, graphics and setup.

<p><img src="art/head-playing.webp" width="100%" alt="Controls and settings"></p>

Keyboard and mouse, XInput, PlayStation, Switch and Steam Controller pads all work, and so does a real Wii Remote with a Nunchuk. Every action can be rebound, and a second player can join in Co-Star Mode.

| Playing with | Opens the settings menu |
|---|---|
| Keyboard | <kbd>F2</kbd>, or <kbd>Cmd</kbd>+<kbd>,</kbd> on a Mac |
| Gamepad | View, Select, Create or −, or hold both sticks in |
| Wii Remote | hold Home |
| VR controllers | hold both sticks in |

<p><img src="art/head-problems.webp" width="100%" alt="Troubleshooting"></p>

| Problem | Fix |
|---|---|
| Setup wants a key | Point it at your Wii common key file, or make an RVZ of the image in Dolphin (right-click the game > Convert File). |
| Setup can't read a `.7z` | Unpack it, then choose the image inside. |
| The AppImage won't start | Your system may not have FUSE. Run it in a terminal with `--appimage-extract-and-run` at the end. |
| Title screen crash on Linux, AMD card | Mesa 26.3.0 and 26.3.1 have a driver bug. FaceShip works around it, and 26.3.2 fixes it. |
| Low frame rate on a Mac with VSync on | Known, cause not found yet. Turn VSync off. |

For anything else, ask on [Discord](https://discord.gg/sQvGqyXDn9) or file an [issue](https://github.com/tangerineturtle1/Faceship/issues). `setup-log.txt` in FaceShip's folder helps with install problems.

<p><img src="art/head-building.webp" width="100%" alt="Building from source"></p>

<a name="building"></a>

With Rust 1.99.1 or newer and your game extracted to `extracted/`:

```
cargo build --release -p sb4
target/release/sb4 build
```

[docs/BUILDING.md](docs/BUILDING.md) covers the options, [Building on Linux](docs/BUILDING.md#building-on-linux) and [macOS](docs/BUILDING.md#macos). [PLAN.md](PLAN.md) has the design and measurements, and [CONTRIBUTING.md](CONTRIBUTING.md) is the place to start for pull requests.

<p><img src="art/head-about.webp" width="100%" alt="License and safety"></p>

FaceShip's code is under the GNU GPL, version 3 or later ([LICENSE](LICENSE)). That covers this project's code only. The game belongs to its owners, and this is a fan project with no connection to Nintendo.

What setup downloads, what the launcher sends, how far each release was tested and the known gaps are written down in [docs/STATUS.md](docs/STATUS.md).
