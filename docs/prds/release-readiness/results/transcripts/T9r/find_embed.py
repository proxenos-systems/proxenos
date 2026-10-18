#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9r: find the embedded guest archive in a proxd binary. Args: PROXD SIZE
import hashlib, mmap, sys
path, size = sys.argv[1], int(sys.argv[2])
with open(path, 'rb') as f:
    m = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
    magic = b'\x28\xb5\x2f\xfd'
    i = m.find(magic); n = 0
    while i != -1:
        n += 1
        if i + size <= len(m):
            h = hashlib.sha256(m[i:i+size]).hexdigest()
            # prints EVERY zstd-magic offset with the sha of the SIZE bytes from there; the
            # embedded archive is the line whose sha matches. As run it stops after 51 magic
            # hits. On the 0.29.0 proxd the matching line was offset 4,717,989 (T9r.jsonl).
            print(i, h)
        i = m.find(magic, i + 1)
        if n > 50: print('too many candidates'); break
