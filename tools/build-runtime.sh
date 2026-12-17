#!/usr/bin/env bash
# Builds the Android runtime that goes inside the .exe:
#   runtime/qemu/     QEMU for Windows (WHPX) with its DLLs, firmware and licenses
#   runtime/android/  Android-x86 kernel, a patched initrd, the ISO, an empty data disk
# Needs (Linux): curl, sha256sum, python3, bsdtar, gzip, mkfs.ext4, qemu-img,
# and the firmware from Ubuntu's qemu-system-data and seabios packages.
# Usage: tools/build-runtime.sh <out-dir>   (downloads are cached in .cache/)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
out=$(realpath -m "${1:?usage: build-runtime.sh <out-dir>}")
cache=$root/.cache
. "$here/runtime.env"
mkdir -p "$cache"

fetch() { # url sha256 file
  if [ ! -f "$3" ] || ! echo "$2  $3" | sha256sum -c --quiet - 2>/dev/null; then
    echo "downloading $(basename "$3")"
    curl -fL --retry 3 -o "$3.part" "$1"
    echo "$2  $3.part" | sha256sum -c --quiet -
    mv "$3.part" "$3"
  fi
}

wheel=$cache/quicksand_qemu.whl
iso=$cache/android-x86_64-9.0-r2.iso
fetch "$QEMU_WHEEL_URL" "$QEMU_WHEEL_SHA256" "$wheel"
fetch "$ANDROID_ISO_URL" "$ANDROID_ISO_SHA256" "$iso"

rm -rf "$out"
mkdir -p "$out/qemu" "$out/android"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# QEMU: the wheel's bin folder as is (exe, DLLs, share/, licenses/).
python3 -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$wheel" "$work/wheel"
cp -r "$work/wheel/quicksand_qemu/bin/." "$out/qemu/"
rm -f "$out/qemu/qemu-img.EXE"
# Option ROMs the wheel leaves out: the VGA BIOSes (virtio-vga is the one the
# app uses) and the APIC helper.
cp /usr/share/seabios/vgabios-virtio.bin /usr/share/seabios/vgabios-stdvga.bin "$out/qemu/share/qemu/"
cp /usr/share/qemu/kvmvapic.bin "$out/qemu/share/qemu/"
# Every ROM the app's QEMU command line loads (see src-tauri/src/vm.rs):
# QEMU on Windows looks only in this folder, so a missing one stops Android.
for rom in bios-256k.bin vgabios-virtio.bin kvmvapic.bin linuxboot_dma.bin; do
  [ -s "$out/qemu/share/qemu/$rom" ] || { echo "runtime: $rom is missing from qemu/share/qemu" >&2; exit 1; }
done
cp "$work/wheel/quicksand_qemu-"*.dist-info/METADATA "$out/qemu/licenses/quicksand-qemu-METADATA.txt" 2>/dev/null || true

# Android: kernel and the ISO as published; the initrd gets one extra script
# (tools/initrd/5-lae) that turns on ADB over TCP for the app.
bsdtar -xf "$iso" -C "$work" kernel initrd.img
cp "$work/kernel" "$out/android/kernel"
cp "$iso" "$out/android/android.iso"
mkdir "$work/initrd"
gzip -dc "$work/initrd.img" | bsdtar -xf - -C "$work/initrd"
install -m 0644 "$here/initrd/5-lae" "$work/initrd/scripts/5-lae"
(cd "$work/initrd" && bsdtar --format newc --uid 0 --gid 0 -cf - . | gzip -9 > "$out/android/initrd.img")

# An empty 8 GB ext4 data disk (a few hundred KB as qcow2), copied on first run.
truncate -s 8G "$work/data.img"
mkfs.ext4 -q -F -L data "$work/data.img"
qemu-img convert -c -O qcow2 "$work/data.img" "$out/android/userdata.qcow2"

cat > "$out/SOURCES.txt" <<TXT
Light Android Emulator runtime

QEMU (GPL-2.0): Windows build from the quicksand-qemu wheel
  $QEMU_WHEEL_URL
  sha256 $QEMU_WHEEL_SHA256
  QEMU source: https://gitlab.com/qemu-project/qemu
  License texts: qemu/licenses/
Firmware: SeaBIOS VGA BIOSes (LGPL-3.0) and QEMU kvmvapic.bin (GPL-2.0), from Ubuntu packages
  seabios and qemu-system-data; source: https://www.seabios.org and the QEMU tree.
Android-x86 9.0-r2 (Apache-2.0, GPL-2.0 for the kernel)
  $ANDROID_ISO_URL
  sha256 $ANDROID_ISO_SHA256
  Source: https://www.android-x86.org/source.html
  Change: scripts/5-lae added to initrd.img (see tools/initrd/5-lae in the app's source).
TXT
du -sh "$out"
