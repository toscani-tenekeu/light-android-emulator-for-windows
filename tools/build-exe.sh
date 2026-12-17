#!/usr/bin/env bash
# Builds the single LightAndroidEmulator .exe on Linux (cross-compiles with mingw-w64).
#   1. the SolidJS UI (dist/)
#   2. the Tauri app for x86_64-pc-windows-gnu
#   3. the starter, with the app and WebView2Loader.dll embedded
#   4. the Android runtime, as a .tar.zst appended to the starter
#   5. the Setup installer (NSIS) and the portable zip, both holding that .exe
# Usage: tools/build-exe.sh [out-dir]   (default: release/)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
out=$(realpath -m "${1:-$root/release}")
target=x86_64-pc-windows-gnu
version=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$root/package.json")
build=$root/.build
mkdir -p "$out" "$build"

cd "$root"
[ -d node_modules ] || npm ci
npm run build

# tauri/custom-protocol makes the app load the bundled dist/ instead of the
# dev server at http://localhost:1420 (the Tauri CLI adds it, plain cargo does not).
(cd src-tauri && cargo build --release --target $target --bin light-android-emulator --features tauri/custom-protocol)
rel=$root/src-tauri/target/$target/release
rm -rf "$build/app" && mkdir -p "$build/app"
cp "$rel/light-android-emulator.exe" "$build/app/LightAndroidEmulator.exe"
cp "$rel/WebView2Loader.dll" "$build/app/"
(cd "$build/app" && bsdtar --format ustar -cf - LightAndroidEmulator.exe WebView2Loader.dll) | zstd -19 -q -f -o "$build/app-bundle.tar.zst"

(cd launcher && LAE_APP_BUNDLE="$build/app-bundle.tar.zst" cargo build --release --target $target)
starter=$root/launcher/target/$target/release/lae-launcher.exe

if [ ! -f "$build/runtime.tar.zst" ] || [ "${REBUILD_RUNTIME:-0}" = 1 ]; then
  "$here/build-runtime.sh" "$build/runtime"
  (cd "$build/runtime" && bsdtar --format ustar -cf - .) | zstd -12 -T0 -q -f -o "$build/runtime.tar.zst"
fi

# The app itself: one .exe with the starter, the app and Android inside.
app_exe="$build/LightAndroidEmulator.exe"
python3 -I "$here/pack.py" "$starter" "$build/runtime.tar.zst" "$app_exe"

# Setup: an installer (NSIS) that puts that .exe in
# %LOCALAPPDATA%\Programs, with shortcuts and an uninstaller.
setup="$out/LightAndroidEmulator_${version}_x64_Setup.exe"
makensis -V2 -DVERSION="$version" -DAPP_EXE="$app_exe" -DROOT="$root" -DOUT="$setup" "$here/installer.nsi"
(cd "$out" && sha256sum "$(basename "$setup")" > "$(basename "$setup").sha256")

# Portable zip: the same .exe with portable.txt beside it, so it keeps its
# data in a "data" folder next to itself instead of %LOCALAPPDATA%.
zip="$out/LightAndroidEmulator_${version}_x64_Portable.zip"
python3 -I "$here/portable-zip.py" "$app_exe" "$root/LICENSE" "$root/THIRD-PARTY.md" "$zip"
(cd "$out" && sha256sum "$(basename "$zip")" > "$(basename "$zip").sha256")
ls -la "$setup" "$zip"
