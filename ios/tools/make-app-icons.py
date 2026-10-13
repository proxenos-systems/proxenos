#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Generate Proxenos Root's app icons: a circle on the system's background.

    ios/tools/make-app-icons.py            # rewrite both sets in place
    ios/tools/make-app-icons.py --check    # exit 1 if a committed PNG differs

Stdlib only (zlib + struct), so the bytes are a pure function of this file:
re-running it must leave `git status` clean, and `--check` says so. Each
set gets the three appearances Xcode's asset catalog offers on iOS:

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
WHITE = (0xFF, 0xFF, 0xFF)

ASSETS = Path(__file__).resolve().parents[1] / "ProxenosRoot/ProxenosRoot/Assets.xcassets"


def coverage():
    """Per-pixel circle coverage in [0, 1], anti-aliased over one pixel."""
    c = (SIZE - 1) / 2
    r = SIZE * DIAMETER / 2
    rows = []
    for y in range(SIZE):
        dy = y - c
        row = []
        for x in range(SIZE):
            d = math.hypot(x - c, dy)
            row.append(min(1.0, max(0.0, r - d + 0.5)))
        rows.append(row)
    return rows


def png(rows, channels):
    """Encode 8-bit rows (each a bytes of SIZE * channels) as a PNG."""
    color_type = {3: 2, 4: 6}[channels]  # RGB, RGBA
    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF))

    ihdr = struct.pack(">IIBBBBB", SIZE, SIZE, 8, color_type, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def blend(fg, bg, a):
    return bytes(round(f * a + b * (1 - a)) for f, b in zip(fg, bg))


def images(cov, color):
    light, dark, tinted = [], [], []
    for row in cov:
        light.append(b"".join(blend(color, WHITE, a) for a in row))
        dark.append(b"".join(bytes(color) + bytes([round(a * 255)]) for a in row))
        tinted.append(b"".join(bytes(WHITE) + bytes([round(a * 255)]) for a in row))
    return {"light": png(light, 3), "dark": png(dark, 4), "tinted": png(tinted, 4)}


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] not in ([], ["--check"]):
        sys.exit("usage: make-app-icons.py [--check]")
    cov = coverage()
    stale = []
    for name, color in RINGS.items():
        for variant, data in images(cov, color).items():
            path = ASSETS / f"{name}.appiconset" / f"{name}-{variant}.png"
            if check:
                if not path.exists() or path.read_bytes() != data:
                    stale.append(str(path))
            else:
                path.write_bytes(data)
                print(f"wrote {path}")
    if stale:
        sys.exit("stale or missing (run ios/tools/make-app-icons.py): " + ", ".join(stale))


if __name__ == "__main__":
    main()
