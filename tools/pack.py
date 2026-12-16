#!/usr/bin/env python3
"""Appends a payload (a .tar.zst) and its footer to an .exe.

Footer, 40 bytes: b"LAE-PAY1", payload offset (u64 LE), payload length
(u64 LE), 16 hex digits of the payload's SHA-256 (it names the unpack folder).
Matches src-tauri/src/payload.rs.
"""
import hashlib
import shutil
import struct
import sys


def main(exe: str, payload: str, out: str) -> None:
    h = hashlib.sha256()
    with open(payload, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    with open(out, "wb") as o:
        with open(exe, "rb") as f:
            shutil.copyfileobj(f, o)
        offset = o.tell()
        with open(payload, "rb") as f:
            shutil.copyfileobj(f, o, 1 << 20)
        length = o.tell() - offset
        o.write(b"LAE-PAY1" + struct.pack("<QQ", offset, length) + h.hexdigest()[:16].encode())
    print(f"{out}: payload {length} bytes at {offset}, id {h.hexdigest()[:16]}")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("usage: pack.py <exe> <payload.tar.zst> <out.exe>")
    main(*sys.argv[1:])
