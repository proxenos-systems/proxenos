#!/usr/bin/env python3
# Edge-level Cargo.lock diff: lock_edges.py <base-rev> (compares against ./Cargo.lock).
import re, subprocess, sys

def parse(text):
    out = {}
    for block in text.split('[[package]]\n')[1:]:
        name = re.search(r'name = "([^"]+)"', block).group(1)
        version = re.search(r'version = "([^"]+)"', block).group(1)
        deps = re.search(r'dependencies = \[(.*?)\]', block, re.S)
        out[(name, version)] = sorted(re.findall(r'"([^"]+)"', deps.group(1))) if deps else []
    return out

base = parse(subprocess.check_output(['git', 'show', f'{sys.argv[1]}:Cargo.lock'], text=True))
now = parse(open('Cargo.lock').read())
print('new nodes:', sorted(set(now) - set(base)))
print('gone nodes:', sorted(set(base) - set(now)))
for key in sorted(set(base) & set(now)):
    if base[key] != now[key]:
        print('edge change', key, '-', sorted(set(base[key]) - set(now[key])), '+', sorted(set(now[key]) - set(base[key])))
