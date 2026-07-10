#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Emit a single-file newc cpio archive (the kernel initramfs format) without
# depending on the `cpio` binary, so the smoke guest builds with no apt/root.
# Usage: mkcpio.py <init-binary> <out.cpio>

import sys


def hexf(n: int) -> bytes:
    return b"%08X" % (n & 0xFFFFFFFF)


def entry(name: str, data: bytes, mode: int, ino: int, nlink: int = 1) -> bytes:
    namebytes = name.encode() + b"\x00"
    hdr = b"070701"
    for field in (ino, mode, 0, 0, nlink, 0, len(data), 0, 0, 0, 0, len(namebytes), 0):
        hdr += hexf(field)
    out = hdr + namebytes
    while len(out) % 4 != 0:
        out += b"\x00"
    out += data
    while len(out) % 4 != 0:
        out += b"\x00"
    return out


def main() -> None:
    init_path, out_path = sys.argv[1], sys.argv[2]
    with open(init_path, "rb") as f:
        data = f.read()
    arch = entry("init", data, 0o100755, ino=1)
    arch += entry("TRAILER!!!", b"", mode=0, ino=0)
    while len(arch) % 512 != 0:
        arch += b"\x00"
    with open(out_path, "wb") as f:
        f.write(arch)
    print(f"wrote {out_path} ({len(arch)} bytes)")


main()
