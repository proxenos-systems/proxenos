#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Generate Proxenos Root's app icons: a circle on the system's background.

    ios/tools/make-app-icons.py            # rewrite both sets in place
    ios/tools/make-app-icons.py --check    # exit 1 if a committed icon's pixels differ

Stdlib only (zlib + struct). The PIXELS are a pure function of this file;
the compressed bytes also depend on the zlib build, so `--check` decodes
each committed PNG and compares its pixel rows and header, not its bytes.
Nothing runs `--check` in CI: run it before committing an icon change.
Each set gets the three appearances Xcode's asset catalog offers on iOS:

- Any (light): the ring's circle on white, RGB with NO alpha channel. The
  App Store refuses a large icon that "can't be transparent nor contain an
  alpha channel" (ITMS-90717).
- Dark: the same circle on a TRANSPARENT background. Apple: "Provide your
  dark app icon with a transparent background so the system-provided
  background can show through."
- Tinted: the circle in white on transparent, i.e. grayscale. Apple:
  "Provide your tinted app icon as a grayscale image."

The ring colours are the operator's (2026-10-12): production blue #007BA7
(the brand cerulean) and beta purple #8A5BC7, chosen for the same relative
luminance as the blue (0.170 vs 0.170), so each clears 3:1 against both a
white and a near-black (#1C1C1E) background.
"""

import math
import struct
import sys
import zlib
from pathlib import Path

SIZE = 1024
# The circle's diameter as a fraction of the canvas. The system masks the
# square to its rounded-rectangle shape, so the circle stays well inside it.
DIAMETER = 0.70

RINGS = {
    "AppIcon": (0x00, 0x7B, 0xA7),
    "AppIconBeta": (0x8A, 0x5B, 0xC7),
}

ASSETS = Path(__file__).resolve().parents[1] / "ProxenosRoot/ProxenosRoot/Assets.xcassets"


def coverage():
    """Per-row circle coverage in [0, 1], anti-aliased over one pixel."""
    c = (SIZE - 1) / 2
    r = SIZE * DIAMETER / 2
    xs = [x - c for x in range(SIZE)]
    return [[min(1.0, max(0.0, r - math.hypot(dx, y - c) + 0.5)) for dx in xs]
            for y in range(SIZE)]


def interleave(channels):
    """One row of pixels from per-channel byte strings of SIZE each."""
    n = len(channels)
    row = bytearray(SIZE * n)
    for i, ch in enumerate(channels):
        row[i::n] = ch
    return bytes(row)


def png(rows, channels):
    """Encode 8-bit rows (each SIZE * channels bytes) as a PNG, filter 0."""
    color_type = {3: 2, 4: 6}[channels]  # RGB, RGBA
    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF))

    ihdr = struct.pack(">IIBBBBB", SIZE, SIZE, 8, color_type, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def decode(data):
    """(IHDR fields, pixel rows) of a non-interlaced 8-bit PNG, unfiltered."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    # Only the chunks this script writes. Any other (tRNS, iCCP, gAMA, sRGB,
    # PLTE, ...) can change how the pixels render, e.g. make the light icon
    # transparent, while the decoded rows still match, so it is stale.
    pos, ihdr, idat = 8, None, b""
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos:pos + 4])
        kind, body = data[pos + 4:pos + 8], data[pos + 8:pos + 8 + length]
        (crc,) = struct.unpack(">I", data[pos + 8 + length:pos + 12 + length])
        if crc != zlib.crc32(kind + body) & 0xFFFFFFFF:
            raise ValueError(f"bad CRC in {kind!r}")
        if kind == b"IHDR":
            ihdr = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        elif kind != b"IEND":
            raise ValueError(f"unexpected chunk {kind!r}")
        pos += 12 + length
    width, height, depth, color_type, _, _, interlace = ihdr
    if depth != 8 or interlace != 0 or color_type not in (2, 6):
        raise ValueError(f"unsupported PNG layout {ihdr}")
    bpp = {2: 3, 6: 4}[color_type]
    stride = width * bpp
    raw = zlib.decompress(idat)
    rows, prev = [], bytearray(stride)
    for y in range(height):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        if f == 0:  # this script writes filter 0 only; others take the loop
            rows.append(bytes(line))
            prev = line
            continue
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            cc = prev[i - bpp] if i >= bpp else 0
            if f == 1:
                line[i] = (line[i] + a) & 0xFF
            elif f == 2:
                line[i] = (line[i] + b) & 0xFF
            elif f == 3:
                line[i] = (line[i] + (a + b) // 2) & 0xFF
            elif f == 4:
                p = a + b - cc
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - cc)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else cc)) & 0xFF
            elif f != 0:
                raise ValueError(f"bad filter {f}")
        rows.append(bytes(line))
        prev = line
    return ihdr, rows


def images(cov):
    """Rows per (set, variant); the tinted rows are ring-independent."""
    alpha = [bytes(round(a * 255) for a in row) for row in cov]
    full = bytes([0xFF]) * SIZE
    tinted = [interleave([full, full, full, al]) for al in alpha]
    out = {}
    for name, color in RINGS.items():
        solid = [bytes([ch]) * SIZE for ch in color]
        light = [interleave([bytes(round(ch * a + 0xFF * (1 - a)) for a in row)
                             for ch in color]) for row in cov]
        dark = [interleave(solid + [al]) for al in alpha]
        out[(name, "light")] = (light, 3)
        out[(name, "dark")] = (dark, 4)
        out[(name, "tinted")] = (tinted, 4)
    return out


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] not in ([], ["--check"]):
        sys.exit("usage: make-app-icons.py [--check]")
    stale = []
    for (name, variant), (rows, channels) in images(coverage()).items():
        path = ASSETS / f"{name}.appiconset" / f"{name}-{variant}.png"
        if check:
            want = (SIZE, SIZE, 8, {3: 2, 4: 6}[channels], 0, 0, 0)
            try:
                ihdr, got = decode(path.read_bytes())
            except (OSError, ValueError, zlib.error, struct.error) as e:
                stale.append(f"{path} ({e})")
                continue
            if ihdr != want or got != rows:
                stale.append(str(path))
        else:
            path.write_bytes(png(rows, channels))
            print(f"wrote {path}")
    if stale:
        sys.exit("stale or missing (run ios/tools/make-app-icons.py): " + ", ".join(stale))


if __name__ == "__main__":
    main()
