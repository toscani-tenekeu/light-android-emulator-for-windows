# Light Android Emulator for Windows

A small Android emulator for Windows, built with Rust ([Tauri 2](https://tauri.app)) and [SolidJS](https://www.solidjs.com). Its look follows [Rekko](https://github.com/toscani-tenekeu/rekko).

The app is **one .exe** with everything inside: the app, the QEMU engine and an Android 9 (Android-x86) image. No Android Studio, no adb. Get it as an installer or as a portable zip.

## Use it

1. Download from the releases page:
   - `LightAndroidEmulator_<version>_x64_Setup.exe`: the installer. It installs for your user only (no admin rights), adds a desktop and Start menu shortcut, and an uninstaller in Settings > Apps. Android's data goes to `%LOCALAPPDATA%\LightAndroidEmulator`.
   - `LightAndroidEmulator_<version>_x64_Portable.zip`: nothing to install. Unzip anywhere (a USB drive works) and run `LightAndroidEmulator.exe`. Everything stays in the `data` folder next to it.
2. Start it. The first start unpacks Android (about 1.1 GB). Later starts skip this.
3. Android starts by itself. The first boot takes a few minutes, later boots are faster.
4. To install an app, drag an `.apk` file onto the window, or press the install button in the side menu. A file dropped while Android is still starting installs once it is ready.

Back, home and recent apps sit in a bar under the screen. The side menu on the left (power, volume, rotate, screenshot saved to `Pictures\Light Android Emulator`, install APK, apps, settings) hides itself and slides out when the mouse reaches the left edge; its pin button locks it open.

The mouse works as a finger. The keyboard types into Android while the screen has focus (click it first). The mouse wheel scrolls.

### Make it fast: turn on Windows Hypervisor Platform

Without hardware speed-up Android still runs, but slowly. To turn it on:

1. Settings in the app, then **Open Windows Features** (Windows asks for admin rights), or run `optionalfeatures.exe` as administrator.
2. Tick **Windows Hypervisor Platform**, press OK, restart the PC.

Virtualization must also be on in the PC's BIOS/UEFI (Intel VT-x or AMD-V). Task Manager's "Virtualization: Enabled" only means this BIOS part. Settings checks each part and says which one is missing.

### Settings

- **Device:** phone (720 x 1280) or tablet (1280 x 800)
- **Memory** and **processor cores** given to Android
- **Speed-up:** hardware (WHPX) or software only, with what is missing when hardware is off
- **Theme:** dark or light
- **Erase Android:** deletes every app and file inside the emulator

## Limits of version 0.1

- Android 9 for x86. Apps that ship only ARM code don't install (the app says so). Most apps from APK sites that include x86 builds work.
- No Google Play: install APK files instead.
- No sound, no camera, no GPS, no hardware graphics acceleration.
- The .exe is not signed, so Windows SmartScreen may warn on first run ("More info", then "Run anyway").
- The emulator's screen (VNC) and ADB listen on `127.0.0.1` only, without a password, while it runs.
- Tested on Linux: the .exe unpacks, Android boots in software mode (about 2.5 min with 4 cores) and APKs install. Not yet tried on a real Windows PC, so the Windows-only parts (WHPX speed-up, the WebView window) are untested.

## Build it

The full .exe is built on Linux, cross-compiled with mingw-w64:

```sh
sudo apt install mingw-w64 libarchive-tools zstd qemu-utils qemu-system-data seabios e2fsprogs nsis
rustup target add x86_64-pc-windows-gnu
npm ci
tools/build-exe.sh            # writes release/LightAndroidEmulator_<version>_x64_Setup.exe and _Portable.zip
```

A push to `master` whose version has no tag yet builds both files on GitHub Actions, checks on Windows that the packed QEMU starts with only the files in the package, and publishes the release, with notes from `CHANGELOG.md` (same as Rekko).

`tools/build-runtime.sh` downloads the pinned QEMU and Android files (`tools/runtime.env`, checked by SHA-256), and `tools/pack.py` appends them to the starter.

`tools/installer.nsi` is the Setup (NSIS, built with `makensis`). It installs that one .exe to `%LOCALAPPDATA%\Programs\Light Android Emulator`. Uninstalling removes the unpacked app and Android, and asks before deleting the apps and files inside the emulator.

How the one file works: `launcher/` is a tiny starter. It holds the app and `WebView2Loader.dll` (embedded at build time) and has the Android runtime appended after it. On start it unpacks the app (a few MB, once per version) and runs it, and the app unpacks the runtime with a progress screen.

For development on Windows: `npm ci`, then `npx tauri dev` with a runtime folder from `tools/build-runtime.sh` set in `LAE_RUNTIME`.

Code layout:

- `src/`: SolidJS UI, VNC client (`rfb.ts`), keyboard map (`keys.ts`)
- `src-tauri/src/vm.rs`: QEMU start, stop and arguments
- `src-tauri/src/adb.rs`: a small ADB client over TCP (installs, key presses)
- `src-tauri/src/payload.rs`, `runtime.rs`: the payload inside the .exe
- `launcher/`: the one-file starter
- `tools/`: building the runtime and the .exe

## License

Light Android Emulator is AGPL-3.0-or-later (see `LICENSE`). The .exe also carries third-party software under its own licenses, listed in `THIRD-PARTY.md`.
