#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Build a fuzz target's harvested seed archive, reproducibly.

    scripts/fuzz-seed-archive.py <merged corpus dir> <named seeds dir> <output.zip>

`<target>_seed_corpus.zip` (the OSS-Fuzz name) holds what a corpus merge kept
beyond the named seeds, which stay plain files because a test pins them by
name; a file whose bytes equal a named seed is left out. The same inputs give
the same bytes on any host: sorted entries, a fixed timestamp and mode, no
extra fields, and STORED rather than deflated, because deflate's output differs
between zlib builds (measured: macOS against Fedora's zlib-ng). Git compresses
the archive anyway. scripts/fuzz.sh extracts it beside the named seeds.
"""
import pathlib
import sys
import zipfile


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    merged, named, output = map(pathlib.Path, sys.argv[1:])
    seeds = {p.read_bytes() for p in named.iterdir() if p.is_file()}
    entries = 0
    with zipfile.ZipFile(output, "w", zipfile.ZIP_STORED) as archive:
        for path in sorted(p for p in merged.iterdir() if p.is_file()):
            data = path.read_bytes()
            if data in seeds:
                continue
            info = zipfile.ZipInfo(path.name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)
            entries += 1
    if entries == 0:
        sys.exit(f"{merged}: nothing beyond the named seeds")
    print(f"{output}: {entries} entries, {output.stat().st_size} bytes")


main()
