#!/usr/bin/python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Record what the AppImage takes from its build host (owed release-readiness t13/72).

    /usr/bin/python3 -I tools/licences/appimage-licences.py APPDIR OUT_DIR

scripts/build-app-appimage-linux.sh runs it on the unpacked AppImage, before it adds our
own files. python3-apt (Ubuntu's package) reads the host's package database. Writes:

  APPDIR/usr/share/doc/<package>/copyright  where linuxdeploy left one out
  OUT_DIR/appimage-packages.jsonl           one JSON object per package, with its files
  OUT_DIR/APPIMAGE-LICENSES.txt             the texts of the parts no package carries, and
                                            the common licences that Ubuntu's files point to

It fails on a file that no installed package, components.json or the lists below account for,
and on a package without a copyright file.

A file is matched to its package by name: linuxdeploy rewrites the libraries it copies, so
their bytes match nothing.
"""
import collections
import json
import os
import shutil
import sys

import apt

# Ours, from tauri.conf.json and the sidecar.
OURS = {
    "Proxenos.png",
    "usr/bin/proxd",
    "usr/bin/proxenos-app",
    "usr/share/applications/Proxenos.desktop",
    "usr/share/icons/hicolor/512x512/apps/proxenos-app.png",
}
# Lists that the GTK plugin makes on the build host.
CACHES = {
    "usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache",
    "usr/lib/gio/modules/giomodule.cache",
    "usr/lib/gtk-3.0/3.0.0/immodules.cache",
    "usr/share/glib-2.0/schemas/gschemas.compiled",
}

appdir, out_dir = sys.argv[1:]
here = os.path.dirname(os.path.abspath(__file__))
failures = []


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read()


components = json.loads(read(os.path.join(here, "components.json")))
parts = {name: c for name, c in components.items() if "appimage" in c}
known = OURS | CACHES | {f for c in parts.values() for f in c["appimage"]}

# The tooling that scripts/fetch-appimage-tooling.sh checks: a bump there must reach
# components.json, whose versions and texts are for one exact file.
tooling = read(os.path.join(here, "../../scripts/appimage-tooling.sha256"))
for name, c in parts.items():
    if "sha256" in c and c["sha256"] not in tooling:
        failures.append(f"{name}: components.json is for a file that appimage-tooling.sha256 does not name")

# Native packages only: another architecture's is "zlib1g:i386", with the same shortname.
installed = {p.name: p for p in apt.Cache() if p.is_installed and p.name == p.shortname}
holders = collections.defaultdict(set)  # a real file -> the packages that hold it
targets = collections.defaultdict(set)  # a file or link name -> the real files it stands for
docs = {}
for name, package in installed.items():
    for path in package.installed_files:
        if path.endswith(f"/usr/share/doc/{name}"):
            docs[name] = os.path.join(path, "copyright")
        if os.path.isfile(path):
            real = os.path.realpath(path)
            targets[os.path.basename(path)].add(real)
            if not os.path.islink(path):
                holders[real].add(name)

files = collections.defaultdict(list)
for folder, _, names in os.walk(appdir):
    for name in names:
        path = os.path.join(folder, name)
        rel = os.path.relpath(path, appdir)
        if os.path.islink(path) or rel in known:
            continue
        doc = rel.split("/")
        if doc[:3] == ["usr", "share", "doc"] and doc[4:] == ["copyright"]:
            owners = {doc[3]} & installed.keys()
        else:
            owners = set().union(*(holders[real] for real in targets.get(name, ())))
        if len(owners) != 1:
            found = ", ".join(sorted(owners)) or "no installed package"
            failures.append(f"{rel}: comes from {found}, and components.json does not name it")
            continue
        files[owners.pop()].append(rel)

records = []
for name in sorted(files):
    version = installed[name].installed
    kept = os.path.join(appdir, "usr/share/doc", name, "copyright")
    if not os.path.isfile(kept):
        source = docs.get(name, "")
        if not os.path.isfile(source) or not read(source).strip():
            failures.append(f"{name}: no copyright file")
            continue
        os.makedirs(os.path.dirname(kept), exist_ok=True)
        shutil.copyfile(source, kept)
        os.chmod(kept, 0o644)
    records.append(
        {
            "package": name,
            "version": version.version,
            "architecture": version.architecture,
            "source": version.source_name,
            "source_version": version.source_version,
            "built_using": version.record.get("Built-Using", ""),
            "static_built_using": version.record.get("Static-Built-Using", ""),
            "files": sorted(files[name]),
        }
    )

texts = collections.defaultdict(list)  # text -> the names it belongs to
for name, c in sorted(parts.items()):
    for text in c["texts"]:
        texts[read(os.path.join(here, "texts", text))].append(f"{name} {c['version']}")
common = "/usr/share/common-licenses/"
for path in sorted(installed["base-files"].installed_files if "base-files" in installed else ()):
    if common in path and os.path.isfile(path):
        texts[read(path)].append(path[path.index(common) :])
if not any(of[0].startswith(common) for of in texts.values()):
    failures.append(f"no common licences from base-files under {common}")

if failures:
    for failure in failures:
        print(f"appimage-licences: FAIL {failure}", file=sys.stderr)
    sys.exit(1)
rule = "=" * 80
with open(os.path.join(out_dir, "appimage-packages.jsonl"), "w", encoding="utf-8") as f:
    for record in records:
        f.write(json.dumps(record, ensure_ascii=False) + "\n")
with open(os.path.join(out_dir, "APPIMAGE-LICENSES.txt"), "w", encoding="utf-8") as f:
    for text, of in texts.items():
        f.write("\n".join([rule, *of, rule, "", text.rstrip(), "", ""]))
        f.write("\n")
count = sum(len(r["files"]) for r in records)
print(f"appimage-licences: ok ({len(records)} packages, {count} files, {len(parts)} other parts)")
