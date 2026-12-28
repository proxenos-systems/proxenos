#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Make and check one archive of the third-party sources we publish (owed release-readiness t13/72).

Runs inside the container that source-archive.sh starts; that script says what goes in and out.

    source-archive.py pack ARCHIVE IN OUT      fetch every source, write OUT/ARCHIVE.tar
    source-archive.py check ARCHIVE IN TAR     fail unless TAR holds what IN asks for

IN holds components.json; manifests/*.jsonl, one JSON object a line, each a package (the lists
that guest-licences.sh and appimage-licences.py write) or a crate (licences.mjs generate
--crates); build/, files that go in as they are; and images/, the guest archives whose own package database must
agree with the manifest of the same name.
"""
import glob
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

from debian.deb822 import Dsc, PkgRelation, Sources

# Every archive, and who made its packages. source-runtimes holds none.
DISTRIBUTION = {
    "source-linux-guests": "debian",
    "source-macos-guest": "debian",
    "source-windows-guest": "debian",
    "source-appimage": "ubuntu",
    "source-runtimes": None,
}
LAUNCHPAD = "https://api.launchpad.net/1.0/ubuntu/+archive/primary"
# GitHub refuses a release file of 2 GiB. Well below it, so that we hear of it early.
LARGEST = 2_000_000_000
README = """Sources of third-party software in Proxenos's builds.

packages/   each Debian or Ubuntu source package, as its distribution published it
upstream/   what no package manager carries, from its own project
crates/     Rust crates under the MPL-2.0
manifests/  the package lists of the files these sources belong to
build/      our own scripts and configuration for what we compile from them
SHA256SUMS  every other file here
"""


class Failed(Exception):
    pass


def run(*cmd, cwd=None):
    """The command's output. A server may be busy: five tries, further and further apart."""
    for wait in (10, 30, 60, 120, None):
        done = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
        if done.returncode == 0:
            return done.stdout
        print(f"{' '.join(cmd)}: exit {done.returncode}\n{done.stdout[-2000:]}", file=sys.stderr)
        if wait is None:
            raise Failed(f"{' '.join(cmd)}: exit {done.returncode}, five times")
        time.sleep(0 if "SOURCE_ARCHIVE_NO_WAIT" in os.environ else wait)


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        while block := f.read(1 << 20):
            digest.update(block)
    return digest.hexdigest()


def fetch(url, path, want):
    run("curl", "-fsSL", "-o", path, url)
    if sha256(path) != want:
        raise Failed(f"{url}: sha256 {sha256(path)}, not {want}")


def wanted(archive, folder):
    """What the manifests ask for: source packages and crates, each as (name, version)."""
    packages, crates = set(), set()
    for path in sorted(glob.glob(os.path.join(folder, "manifests", "*.jsonl"))):
        with open(path, encoding="utf-8") as f:
            entries = [json.loads(line) for line in f]
        # Without packages the list is the crates', and a build may link none under the MPL-2.0.
        if not entries and DISTRIBUTION[archive]:
            raise Failed(f"{os.path.basename(path)}: names nothing")
        for entry in entries:
            if "crate" in entry:
                crates.add((entry["crate"], entry["version"]))
                continue
            packages.add((entry["source"], entry["source_version"]))
            # What was compiled into the package from other sources.
            for field in ("built_using", "static_built_using"):
                for either in PkgRelation.parse_relations(entry[field]) if entry[field] else ():
                    for one in either:
                        if not one["version"] or one["version"][0] != "=":
                            raise Failed(f"{entry['package']}: {field} names no exact version: {one}")
                        packages.add((one["name"], one["version"][1]))
    return sorted(packages), sorted(crates)


def parts(archive, folder):
    """The components.json entries whose sources go into this archive."""
    with open(os.path.join(folder, "components.json"), encoding="utf-8") as f:
        components = json.load(f)
    ours = {}
    for name, component in components.items():
        # One archive by name, or a list of them.
        named = component.get("archive", [])
        named = [named] if isinstance(named, str) else named
        for one in named:
            if one not in DISTRIBUTION:
                raise Failed(f"components.json, {name}: {one} is no archive")
        # A bump that leaves the source behind would fetch the old one, whose sum is right.
        version, first = component["version"], component["sources"][0]
        for text in (first["file"], first.get("url", first["file"])):
            if " " not in version and version not in text:
                raise Failed(f"components.json, {name} {version}: its source is another version's, {text}")
        if archive in named:
            ours[name] = component
    return ours


def package_dir(tree, name, version):
    # An epoch's colon, written as Debian's own file names write it.
    return os.path.join(tree, "packages", f"{name}_{version}".replace(":", "%3a"))


def upstream_file(tree, name, component, source):
    # A version that is a phrase, not a number, stays out of the folder's name.
    version = component["version"]
    return os.path.join(tree, "upstream", name if " " in version else f"{name}-{version}", source["file"])


def check_package(folder, name, version):
    """The folder holds this very source package, whole: each file its .dsc lists, by sha256."""
    found = glob.glob(os.path.join(folder, "*.dsc"))
    if len(found) != 1:
        raise Failed(f"{name} {version}: {len(found)} .dsc files")
    with open(found[0], encoding="utf-8") as f:
        dsc = Dsc(f)
    if (dsc["Source"], dsc["Version"]) != (name, version):
        raise Failed(f"{name} {version}: the .dsc is for {dsc['Source']} {dsc['Version']}")
    for entry in dsc["Checksums-Sha256"]:
        path = os.path.join(folder, entry["name"])
        if not os.path.isfile(path) or sha256(path) != entry["sha256"]:
            raise Failed(f"{name} {version}: {entry['name']} is missing or is another file")


def prove(dsc, name, version):
    """Fail unless the .dsc's uploader signed it or Debian's signed source index lists it.

    debsnap runs dscverify too and ignores its answer. Not every uploader's key is in
    debian-keyring, so the index is the second proof: apt checked its signature.
    """
    signed = subprocess.run(("dscverify", dsc), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    if signed.returncode == 0:
        print("  proof: the uploader's signature", flush=True)
        return
    print(signed.stdout, file=sys.stderr)
    index = subprocess.run(("apt-cache", "showsrc", "--only-source", name), stdout=subprocess.PIPE, text=True).stdout
    for entry in Sources.iter_paragraphs(index.splitlines(keepends=True), use_apt_pkg=False):
        listed = [f["sha256"] for f in entry["Checksums-Sha256"] if f["name"].endswith(".dsc")]
        if (entry["Package"], entry["Version"], listed) == (name, version, [sha256(dsc)]):
            print("  proof: Debian's signed index", flush=True)
            return
    raise Failed(f"{name} {version}: dscverify refuses its .dsc, and Debian's signed index does not list that file")


def fetch_package(distribution, folder, name, version):
    if distribution == "debian":
        run("debsnap", "--force", "--destdir", folder, name, version)
    else:
        os.makedirs(folder)
        run("pull-lp-source", "--download-only", name, version, cwd=folder)
        # It cannot check the signature: Ubuntu publishes no keyring of its
        # uploaders. So each file is compared with the sum Launchpad gives.
        query = {"ws.op": "getPublishedSources", "source_name": name, "version": version, "exact_match": "true"}
        ask = [arg for key, value in query.items() for arg in ("--data-urlencode", f"{key}={value}")]
        published = json.loads(run("curl", "-fsS", "--get", *ask, LAUNCHPAD))["entries"]
        if not published:
            raise Failed(f"{name} {version}: Launchpad names no such source")
        urls = json.loads(run("curl", "-fsS", published[0]["self_link"] + "?ws.op=sourceFileUrls&include_meta=true"))
        sums = {os.path.basename(u["url"]): u["sha256"] for u in urls}
        for path in glob.glob(os.path.join(folder, "*")):
            if sums.get(os.path.basename(path)) != sha256(path):
                raise Failed(f"{name} {version}: {os.path.basename(path)} is not the file Launchpad has")
    check_package(folder, name, version)
    if distribution == "debian":
        prove(glob.glob(os.path.join(folder, "*.dsc"))[0], name, version)


def fetch_git(source, path, first):
    """A commit's files, or the paths named, as one tar.zst. Returns the checkout."""
    work = tempfile.mkdtemp()
    git = ("git", "-C", work)
    run(*git, "init", "-q")
    run(*git, "remote", "add", "origin", source["git"])
    if "paths" in source:
        run(*git, "sparse-checkout", "set", "--no-cone", *source["paths"])
    run(*git, "fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", source["commit"])
    run(*git, "checkout", "-q", "FETCH_HEAD")
    if "named_in" in source:
        with open(os.path.join(first, source["named_in"]), encoding="utf-8") as f:
            if source["commit"] not in f.read():
                raise Failed(f"{source['git']}: {source['named_in']} does not name commit {source['commit']}")
    shutil.rmtree(os.path.join(work, ".git"))
    top = os.path.basename(path).removesuffix(".tar.zst")
    write_tar(work, top, path.removesuffix(".zst"))
    run("zstd", "-q", "--rm", "-12", "--long=27", "-T4", path.removesuffix(".zst"), "-o", path)
    return work


def fetch_crate(folder, name, version):
    path = os.path.join(folder, f"{name}-{version}.crate")
    # crates.io's index: a folder made of the name's first letters.
    low = name.lower()
    where = f"{len(low)}/{low}" if len(low) < 3 else f"3/{low[0]}/{low}" if len(low) == 3 else f"{low[:2]}/{low[2:4]}/{low}"
    rows = [json.loads(row) for row in run("curl", "-fsS", f"https://index.crates.io/{where}").splitlines()]
    sums = [row["cksum"] for row in rows if row["vers"] == version]
    if len(sums) != 1:
        raise Failed(f"{name} {version}: crates.io lists it {len(sums)} times")
    fetch(f"https://static.crates.io/crates/{name}/{name}-{version}.crate", path, sums[0])


def write_tar(tree, top, path):
    """The same bytes for the same files: sorted, no owner, one date, plain modes."""

    def plain(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        info.mtime = 1
        # Readable by all: tempfile's folders are not, and the umask varies.
        if info.isdir() or info.isreg():
            info.mode = 0o755 if info.isdir() or info.mode & 0o100 else 0o644
        return info

    with tarfile.open(path, "w", format=tarfile.PAX_FORMAT) as tar:
        tar.add(tree, arcname=top, filter=plain)


def sums(tree):
    rows = []
    for folder, _, names in os.walk(tree):
        for name in names:
            rel = os.path.relpath(os.path.join(folder, name), tree)
            if rel != "SHA256SUMS":
                rows.append(f"{sha256(os.path.join(tree, rel))}  {rel}\n")
    return "".join(sorted(rows, key=lambda row: row[66:]))


def pack(archive, folder, out):
    tree = tempfile.mkdtemp()
    packages, crates = wanted(archive, folder)
    if packages and not DISTRIBUTION[archive]:
        raise Failed(f"{archive} takes no packages")
    with open(os.path.join(tree, "README.txt"), "w", encoding="utf-8") as f:
        f.write(README)
    for name in ("manifests", "build"):
        if os.path.isdir(os.path.join(folder, name)):
            shutil.copytree(os.path.join(folder, name), os.path.join(tree, name))
    for n, (name, version) in enumerate(packages, 1):
        print(f"[{n}/{len(packages)}] {name} {version}", flush=True)
        os.makedirs(os.path.join(tree, "packages"), exist_ok=True)
        fetch_package(DISTRIBUTION[archive], package_dir(tree, name, version), name, version)
    for name, component in parts(archive, folder).items():
        first = None
        for source in component["sources"]:
            path = upstream_file(tree, name, component, source)
            print(f"{name} {component['version']}: {source['file']}", flush=True)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            if "git" in source:
                checkout = fetch_git(source, path, first)
                first = first or checkout
            else:
                fetch(source["url"], path, source["sha256"])
    for name, version in crates:
        os.makedirs(os.path.join(tree, "crates"), exist_ok=True)
        fetch_crate(os.path.join(tree, "crates"), name, version)
    with open(os.path.join(tree, "SHA256SUMS"), "w", encoding="utf-8") as f:
        f.write(sums(tree))
    write_tar(tree, archive, os.path.join(out, f"{archive}.tar"))
    print(f"source-archive: packed {archive} ({len(packages)} packages, {len(crates)} crates)")


def image_packages(image):
    """(package, version) of every package in a guest archive, from its own dpkg database."""
    work = tempfile.mkdtemp()
    run("tar", "--zstd", "-xf", image, "-C", work)
    admin = os.path.join(work, "var/lib/dpkg")
    disks = glob.glob(os.path.join(work, "rootdisk.*"))
    if disks:
        admin, disk = os.path.join(work, "dpkg"), disks[0]
        if disk.endswith(".vhdx"):
            disk = os.path.join(work, "disk.raw")
            run("qemu-img", "convert", "-f", "vhdx", "-O", "raw", disks[0], disk)
        run("debugfs", "-R", f"rdump /var/lib/dpkg {work}", disk)
    rows = run("dpkg-query", f"--admindir={admin}", "-W", "-f", '["${Package}","${Version}","${db:Status-Status}"]\n')
    shutil.rmtree(work)
    return {(p, v) for p, v, status in map(json.loads, rows.splitlines()) if status == "installed"}


def check(archive, folder, tar_path):
    if os.path.getsize(tar_path) > LARGEST:
        raise Failed(f"{archive}: {os.path.getsize(tar_path)} bytes, more than {LARGEST}")
    work = tempfile.mkdtemp()
    run("tar", "-xf", tar_path, "-C", work)
    tree = os.path.join(work, archive)
    with open(os.path.join(tree, "SHA256SUMS"), encoding="utf-8") as f:
        if f.read() != sums(tree):
            raise Failed("SHA256SUMS is not the list of the files in the archive")
    ours = {name: sorted(os.listdir(os.path.join(root, "manifests"))) for name, root in (("in", folder), ("tar", tree))}
    if ours["in"] != ours["tar"]:
        raise Failed(f"the archive holds the manifests {ours['tar']}, not {ours['in']}")
    for name in ours["in"]:
        if sha256(os.path.join(folder, "manifests", name)) != sha256(os.path.join(tree, "manifests", name)):
            raise Failed(f"{name} in the archive is another manifest")
    packages, crates = wanted(archive, folder)
    for name, version in packages:
        check_package(package_dir(tree, name, version), name, version)
    for name, component in parts(archive, folder).items():
        for source in component["sources"]:
            path = upstream_file(tree, name, component, source)
            if not os.path.isfile(path) or sha256(path) != source.get("sha256", sha256(path)):
                raise Failed(f"{name} {component['version']}: {source['file']} is missing or is another file")
    for name, version in crates:
        if not os.path.isfile(os.path.join(tree, "crates", f"{name}-{version}.crate")):
            raise Failed(f"{name} {version}: no crate file")
    images = sorted(glob.glob(os.path.join(folder, "images", "*.tar.zst")))
    for image in images:
        manifest = os.path.basename(image).removesuffix(".tar.zst") + "-packages.jsonl"
        with open(os.path.join(folder, "manifests", manifest), encoding="utf-8") as f:
            listed = {(p["package"], p["version"]) for p in map(json.loads, f)}
        differ = sorted(image_packages(image) ^ listed)
        if differ:
            raise Failed(f"{manifest} and the image's own package database differ: {differ}")
    shutil.rmtree(work)
    print(f"source-archive: ok {archive} ({len(packages)} packages, {len(crates)} crates, {len(images)} images compared)")


def main():
    action, archive, folder, last = sys.argv[1:]
    if archive not in DISTRIBUTION:
        raise Failed(f"{archive}: no such archive")
    {"pack": pack, "check": check}[action](archive, folder, last)


try:
    main()
except (Failed, OSError, KeyError) as error:
    sys.exit(f"source-archive: FAIL {error if isinstance(error, Failed) else repr(error)}")
