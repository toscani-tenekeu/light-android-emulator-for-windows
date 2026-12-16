"""Writes the portable zip: LightAndroidEmulator.exe, portable.txt and the
licenses. The .exe is already compressed, so it is stored as is.

usage: portable-zip.py <exe> <LICENSE> <THIRD-PARTY.md> <out.zip>
"""
import sys
import zipfile

exe, license_file, third_party, out = sys.argv[1:5]
note = (
    "Portable mode: Light Android Emulator keeps the app, Android and all its\r\n"
    "data in the \"data\" folder next to LightAndroidEmulator.exe.\r\n"
    "Delete this file to use %LOCALAPPDATA%\\LightAndroidEmulator instead.\r\n"
)
with zipfile.ZipFile(out, "w", allowZip64=True) as z:
    z.write(exe, "LightAndroidEmulator/LightAndroidEmulator.exe", compress_type=zipfile.ZIP_STORED)
    z.writestr("LightAndroidEmulator/portable.txt", note, compress_type=zipfile.ZIP_DEFLATED)
    z.write(license_file, "LightAndroidEmulator/LICENSE.txt", compress_type=zipfile.ZIP_DEFLATED)
    z.write(third_party, "LightAndroidEmulator/THIRD-PARTY.md", compress_type=zipfile.ZIP_DEFLATED)
print(out)
