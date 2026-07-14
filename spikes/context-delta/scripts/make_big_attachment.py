#!/usr/bin/env python3
"""Build the M5 repeat-attachment payload: a VALID PNG padded to ~1.5 MB.

The worst payload class the PRD names is a vision chat re-sending the same
1-2 MB image every turn. scripts/synthetic.png is tiny, so this pads it with
one private ancillary chunk ("spKe") of SEEDED pseudo-random bytes: still a
spec-valid PNG every decoder renders (unknown ancillary chunks are skipped),
but incompressible at the size that makes the repeat-attachment savings
representative. Deterministic (seed 42) — both hosts can regenerate the
byte-identical file. Output is gitignored (mesh-fixtures/).

Usage: python3 scripts/make_big_attachment.py [--size 1500000] [--out path]
"""

import argparse
import pathlib
import random
import struct
import zlib

HERE = pathlib.Path(__file__).resolve().parent

ap = argparse.ArgumentParser()
ap.add_argument("--size", type=int, default=1_500_000, help="pad chunk bytes")
ap.add_argument(
    "--out",
    default=str(HERE.parent / "mesh-fixtures" / "big-attachment.png"),
)
args = ap.parse_args()

src = (HERE / "synthetic.png").read_bytes()
assert src[:8] == b"\x89PNG\r\n\x1a\n", "synthetic.png is not a PNG"

iend = src.rfind(b"IEND")
assert iend > 0, "no IEND chunk"
cut = iend - 4  # start of the IEND chunk's length field

noise = random.Random(42).randbytes(args.size)
chunk_type = b"spKe"  # private ancillary chunk — skipped by decoders
chunk = (
    struct.pack(">I", len(noise))
    + chunk_type
    + noise
    + struct.pack(">I", zlib.crc32(chunk_type + noise) & 0xFFFFFFFF)
)

out = pathlib.Path(args.out)
out.parent.mkdir(parents=True, exist_ok=True)
out.write_bytes(src[:cut] + chunk + src[cut:])
print(f"{out} ({out.stat().st_size} bytes)")
