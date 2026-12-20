#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Refuse a NEW private-network address literal anywhere in the tracked tree.

The go-forward rule of the homelab-exposure item
(docs/release-engineering-followups.md): no IP literals for private hosts,
hosts by name only, enforced by a check rather than by prose. It is a
RATCHET, not a scrub: files that carry a literal today are listed in
`scripts/private-address-allowlist.tsv`, each pinned by its hit count AND a
digest of its literal set, so a grandfathered file can neither gain a literal
nor swap one for another. The re-number scrub shrinks that list.

Refused ranges: 10/8, 172.16/12, 192.168/16, 100.64/10 (CGNAT), 169.254/16
(link-local), fc00/7 (ULA), fe80/10 (IPv6 link-local), and the IPv4-mapped
IPv6 form of each IPv4 range. Loopback and the documentation ranges
(192.0.2/24, 198.51.100/24, 203.0.113/24, 2001:db8/32) pass: a fixture that
only needs "an address that is not loopback" belongs there.

Shapes read, in file text AND in tracked paths:
- a dotted quad, bare or with `:port`, `/prefix`, in a URL, with zero-padded
  octets (read as decimal), with regex-escaped dots (`\\.`), netstat's
  five-part `a.b.c.d.port`, and the reversed `d.c.b.a.in-addr.arpa`;
- a quad with dashes (`ip-a-b-c-d`);
- four octets, decimal or `0x` hex with an optional `u8` suffix, inside
  `[...]`, `{...}`, `Ipv4Addr::new(...)` or `IPv4(...)`;
- eight segments inside `Ipv6Addr::new(...)`;
- any IPv6 literal the `ipaddress` module parses (zones and brackets too).
A quad inside a longer dotted number (a 6+ part version string) is not an
address and does not match.

NOT read (stated, not hidden): whole-address integer/hex/octal encodings
(`0xC0A80101`, `3232235777`, octal-read octets); an address split across
lines or by string concatenation; encoded content (base64, percent- or
HTML-entity escapes, look-alike dots); partial forms (`a.b.c.x`, three-part
subnets, a ULA prefix with no `::`); a quad or dashed form directly after
`digit.` / `digit-` (read as part of a longer number); an IPv6 literal glued
to a key ending in a hex letter (`id:` + address; `listen:` + address is
read); IPv6 forms that embed
IPv4 other than `::ffff:`; a true binary's content for the private ranges (its path is read). A
UTF-16 file with a BOM is read in every mode, and a binary's bytes, read as
latin-1, are read for the denylist (`--diff`, `--local-tree`) and the domain
(`--diff`, the tree mode); `--diff` reads them by the blob ids its diff
names. The domain split across lines or by string concatenation, or encoded
(percent or entity escapes, base64, punycode), is not read either. Nor is any
value in UTF-16 or UTF-32 text with no BOM, in any mode: it reads as a
binary, and its raw bytes put NULs between the characters. Nor is
compressed content (zip or gzip entries, a PNG's deflate data). The shapes'
digits and spaces are ASCII only (re.ASCII): a quad or tuple spaced by an
em space or a no-break space is not read, so a file's text and raw readings
agree on every line for the address shapes. The domain is matched in any
case with Unicode case folding: in the decoded text a look-alike letter (the
Kelvin sign, a long s, a dotted or dotless i) still matches, which the raw
bytes cannot, so the text reading may see more, and the merge keeps it.

Escape: a line carrying `private-address: fixture` is excused, that line
only, for a test whose code under test classifies a private address (or a
doc naming a range base). `third_party/<project>/` is exempt by path
(vendored upstream text; the vendoring drift check sees any edit); the
project-authored files directly under `third_party/` are not.

Output names `path:line` and the range, NEVER the literal (a path carrying
one is redacted), and never a digest of a NEW literal set: after the public
flip a CI log is world-readable.

    python3 -I scripts/check-private-addresses.py               # the tree
    python3 -I scripts/check-private-addresses.py --test        # fixtures
    python3 -I scripts/check-private-addresses.py --pin         # print the
        # allow-list re-pinned to the tree (LOCALLY, at the scrub); it only
        # shrinks: a new entry, a raised count or a literal the file did not
        # hold at HEAD is refused. Growth is a hand edit in a reviewed diff.
        # It measures against the list as last COMMITTED: commit one re-pin
        # before running another.
    python3 -I scripts/check-private-addresses.py --pin-exceptions  # print
        # the exception file with each row's missing sha256 written from the
        # file on disk; a row whose sha256 no longer matches is refused.
    python3 -I scripts/check-private-addresses.py --message F   # commit-msg
    git log --format=%B A..B | ... --message -                  # pre-push
    git diff -U0 -M --full-index A B | python3 -I scripts/check-private-addresses.py --diff
        # a binary section's old and new blobs are read by the full ids on
        # its `index` line (--full-index), from this repository's objects,
        # never by path
    python3 -I scripts/check-private-addresses.py --local-tree  # the tree
        # against the local denylist below, on a machine that holds it

`--message` and `--diff` also consult a LOCAL, untracked denylist of public
infrastructure addresses (one address or CIDR per line, `#` comments) at
$PROXENOS_ADDRESS_DENYLIST, else ~/.config/proxenos/address-denylist. A
tracked list would publish what it protects. The bare tree mode never reads
it: grandfathered evidence already carries such addresses, and CI has no list.

`--message` and `--diff` also refuse the seats' private DNS domain (class B
of owed/release-readiness/t13/86) as a whole name, any case, on every added
line and path, allow-listed or exempt: a host is named by its bare seat name.
The domain is written below as its labels, so this file holds no hit of its
own. The tree mode refuses it too, in every tracked text file, path and
binary's bytes (no exemption, no marker), except where the exception file
below lists the file.

The exception file `scripts/private-value-exceptions.tsv` lists the files that
keep a class-A (a denylisted address) or class-B (the domain) value, each a
closed record whose bytes another record pins: `class<TAB>path<TAB>count<TAB>
sha256<TAB>reason`. The count is exact, both ways (A: denylisted address hits;
B: lines holding the domain), so a listed file can neither gain a hit nor drop
one unseen, and the sha256 is the file's bytes (a symlink's target), so a
same-count swap is refused too. The list only shrinks, by a reviewed edit;
`--pin-exceptions` writes a missing sha256 and never moves one. The tree mode
reads its B
rows; `--local-tree` reads its A rows; `--message` and `--diff` read neither,
so a listed file's new hit is still refused.

`--local-tree` is the scrub's instrument, never CI's: it reads every tracked
text file, path and symlink target, and every binary's bytes read as latin-1
(`third_party/` too), against that denylist ALONE and names
`path:line` and the entry number. The marker does not excuse a denylisted
address; a file the exception file lists for class A passes at exactly its
listed count. It REFUSES to run (exit 2, nothing checked) when the list is absent,
unreadable or empty, or holds a bad line, so a machine without the list
cannot read a pass, and when the tracked tree on disk is not HEAD (a changed
or staged path, a tracked file with nothing on disk, or an assume-unchanged
or skip-worktree path), so a pass speaks for HEAD.

Residuals, named, not mechanised: every mode that lists the tree runs `git
ls-files` or `git status`, which honour GIT_DIR, GIT_WORK_TREE,
GIT_INDEX_FILE and core.fsmonitor, so an inherited index or a lying
fsmonitor changes what is read (CI's environment sets none). CI reads the
exception file's class-A rows only to parse them: their counts and sha256
are checked by `--local-tree`, on a machine that holds the denylist.
The tree mode and `--local-tree` read the checkout, not the blobs: a
`working-tree-encoding` attribute (UTF-16LE is written with no BOM, so the
file reads as a binary), a `filter` attribute's smudge (LFS) or a
sparse checkout makes what is read differ from what is published. CI's
checkout is full, and a tracked attribute comes only by a reviewed edit.
`--local-tree`'s HEAD check reads `git status`, which trusts git's stat
cache: an edit that keeps a file's size and puts its mtime back reads as
HEAD (more easily under core.checkStat=minimal or core.trustctime=false), so
a pass can speak for a tree that is not HEAD; the exception rows' sha256
cover only the listed files. A checkout that rewrites line endings
(core.autocrlf, an eol=crlf attribute) changes every listed file's bytes, so
every exception row's sha256 is refused: it fails closed, and the tree mode
runs on CI's Linux checkout.
"""
import codecs
from collections import Counter
import hashlib
import ipaddress
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = "scripts/private-address-allowlist.tsv"
EXCEPTIONS = "scripts/private-value-exceptions.tsv"
MARKER = "private-address: fixture"
# Class (B): the domain in plain text (ruling rr-classb-plain-text-1), split
# into its labels so that the line itself is no hit.
PRIVATE_DOMAIN = ".".join(("idealsolenoid", "com"))
DOMAIN = re.compile(r"(?<![A-Za-z0-9-])" + re.escape(PRIVATE_DOMAIN) + r"(?![A-Za-z0-9-])",
                    re.IGNORECASE)


def _v4net(a, b, prefix):
    return ipaddress.IPv4Network(((a << 24) | (b << 16), prefix))


RANGES = [
    ("10/8", _v4net(10, 0, 8)),
    ("172.16/12", _v4net(172, 16, 12)),
    ("192.168/16", _v4net(192, 168, 16)),
    ("100.64/10 CGNAT", _v4net(100, 64, 10)),
    ("169.254/16 link-local", _v4net(169, 254, 16)),
    ("fc00/7 ULA", ipaddress.IPv6Network((0xFC00 << 112, 7))),
    ("fe80/10 link-local", ipaddress.IPv6Network((0xFE80 << 112, 10))),
]

# Every shape below is compiled re.ASCII: a Unicode digit or space would join a
# match in a file's decoded text and not in its raw bytes (or the reverse), and
# the two readings meet on each line.
# A dotted run of 4 or 5 numbers (the fifth is netstat's port), dots plain or
# regex-escaped. Not preceded by a digit or `digit.`, and not followed by
# another `.digit`, so a component of a longer dotted number never matches.
_SEP = r"(?:\\?\.)"
DOTTED = re.compile(
    r"(?<![0-9])(?<![0-9]\.)(?<![0-9]\\\.)"
    rf"(\d+){_SEP}(\d+){_SEP}(\d+){_SEP}(\d+)(?:{_SEP}\d+)?"
    rf"(?![0-9])(?!{_SEP}\d)", re.ASCII)
DASHED = re.compile(r"(?<![0-9])(?<![0-9]-)(\d{1,3})-(\d{1,3})-(\d{1,3})-(\d{1,3})(?![0-9])(?!-\d)", re.ASCII)
_OCTET = r"\s*(0[xX][0-9a-fA-F]{1,2}|\d{1,3})(?:_?u8)?\s*"
TUPLE = re.compile(
    rf"(?:\[|\{{|Ipv4Addr::new\(|IPv4\(){_OCTET},{_OCTET},{_OCTET},{_OCTET}[\])}}]", re.ASCII)
_SEGMENT = r"\s*(0[xX][0-9a-fA-F]{1,4}|\d{1,5})(?:_?u16)?\s*"
SEGMENTS = re.compile(r"Ipv6Addr::new\(" + ",".join([_SEGMENT] * 8) + r"\)", re.ASCII)
# Hex groups with at least two colons; `ipaddress` decides what is an address.
# A `:` may precede it only after a non-hex character (`listen:` + address), so
# a start inside a longer address never matches.
V6 = re.compile(r"(?<![0-9A-Za-z.])(?<![0-9A-Fa-f:]:)\[?"
                r"([0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7})(?![0-9A-Za-z:])", re.ASCII)
ARPA = re.compile(r"\.in-addr\.arpa", re.IGNORECASE | re.ASCII)


def _int(text):
    return int(text, 16) if text[:2].lower() == "0x" else int(text, 10)


def _v4(octets):
    values = [_int(o) for o in octets]
    if any(v > 255 for v in values):
        return None
    return ipaddress.IPv4Address(bytes(values))


def addresses(line):
    """Every address literal on the line, in any range."""
    found = []
    for pattern in (DOTTED, DASHED, TUPLE):
        for m in pattern.finditer(line):
            addr = _v4(m.groups()[:4])
            if addr is not None:
                found.append(addr)
                if pattern is DOTTED and ARPA.match(line, m.end()):
                    found.append(_v4(m.groups()[3::-1]))
    for m in SEGMENTS.finditer(line):
        segments = [_int(s) for s in m.groups()]
        if all(s <= 0xFFFF for s in segments):
            found.append(ipaddress.IPv6Address(
                b"".join(s.to_bytes(2, "big") for s in segments)))
    for m in V6.finditer(line):
        try:
            addr = ipaddress.IPv6Address(m.group(1))
        except ValueError:
            continue
        found.append(addr)
        if addr.ipv4_mapped is not None:
            found.append(addr.ipv4_mapped)
    return found


def private_label(addr):
    for label, net in RANGES:
        if addr.version == net.version and addr in net:
            return label
    return None


def _private(line):
    return [(a, label) for a in addresses(line) for label in [private_label(a)] if label]


def private_hits(line):
    """The range labels of the line's private literals (excused by the marker)."""
    if MARKER in line:
        return []
    return [label for _, label in _private(line)]


def shown(path, denylist=()):
    """The path as output may print it: redacted when it carries a literal."""
    if _private(path):
        return "<a path carrying a private literal>"
    if DOMAIN.search(path):
        return "<a path carrying the private domain>"
    return "<a path carrying a denylisted address>" if denylisted(path, denylist) else path


def denylisted(line, denylist):
    """1-based denylist entry numbers the line's literals fall in."""
    if not denylist:  # the tree mode's domain-only pass: nothing to match
        return []
    hits = []
    for addr in addresses(line):
        for n, net in enumerate(denylist, 1):
            if addr.version == net.version and addr in net:
                hits.append(n)
    return hits


def line_hits(line, denylist, private=True):
    """[(kind, label)] for one line, the per-line check of every mode (owed t13/120):
    ("private", range label) per private literal unless the marker excuses it, read only
    when `private`; ("denylisted", entry number) per denylisted address; ("domain", None)
    when the private domain is on the line. Each caller keeps its own keys and words."""
    hits = [("private", label) for label in private_hits(line)] if private else []
    hits += [("denylisted", entry) for entry in denylisted(line, denylist)]
    if DOMAIN.search(line):
        hits.append(("domain", None))
    return hits


def hit_text(kind, label, where=""):
    """A hit's words as a refusal prints them; `where` is " in the path" for a path."""
    if kind == "private":
        return f"private-address literal{where} ({label})"
    if kind == "denylisted":
        return f"denylisted address{where} (entry {label})"
    return f"the private domain{where}"


def denylist_path():
    return Path(os.environ.get("PROXENOS_ADDRESS_DENYLIST")
                or Path.home() / ".config/proxenos/address-denylist")


def load_denylist():
    """(networks, refusals) from the local denylist; ([], []) when absent."""
    path = denylist_path()
    try:
        text = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return [], []
    except OSError as e:
        return [], [f"{path}: unreadable denylist ({e.strerror})"]
    except UnicodeDecodeError:
        return [], [f"{path}: unreadable denylist (not UTF-8)"]
    nets, refusals = [], []
    for n, raw in enumerate(text.splitlines(), 1):
        entry = raw.split("#", 1)[0].strip()
        if not entry:
            continue
        try:
            nets.append(ipaddress.ip_network(entry, strict=False))
        except ValueError:
            refusals.append(f"{path}:{n}: not an address or CIDR")
    return nets, refusals


def parse_allowlist(text):
    """({path: (count, digest, reason)}, refusals)."""
    entries, refusals = {}, []
    for n, raw in enumerate(text.splitlines(), 1):
        if not raw.strip() or raw.startswith("#"):
            continue
        fields = raw.split("\t")
        if (len(fields) != 4 or not (fields[1].isascii() and fields[1].isdigit())
                or not re.fullmatch(r"[0-9a-f]{16}", fields[2]) or not fields[3].strip()):
            refusals.append(f"{ALLOWLIST}:{n}: not `path<TAB>count<TAB>digest<TAB>reason`")
            continue
        path, count, digest, reason = fields[0], int(fields[1]), fields[2], fields[3]
        if any(c in path for c in "*?[") or path.endswith("/"):
            refusals.append(f"{ALLOWLIST}:{n}: entries are files, never globs or directories")
        elif path in entries:
            refusals.append(f"{ALLOWLIST}:{n}: a path listed twice")
        elif count == 0:
            refusals.append(f"{ALLOWLIST}:{n}: a zero count; remove the entry")
        else:
            entries[path] = (count, digest, reason)
    return entries, refusals


def exempt(path):
    return re.match(r"third_party/[^/]+/", path) is not None


def scan(path, text):
    """[(line, label)] for the file's unexcused private literals; line 0 = the path."""
    return [(n, label) for n, line in enumerate([path] + text.splitlines())
            for kind, label in line_hits(line, ()) if kind == "private"]


def digest(lits):
    """A digest of a literal multiset from `literals` (never printed for a new one)."""
    expanded = sorted(a for a, n in lits.items() for _ in range(n))
    return hashlib.sha256("\n".join(expanded).encode()).hexdigest()[:16]


def check_files(files, allow_text):
    """files: {path: text}. Return (hits scanned, refusals)."""
    entries, refusals = parse_allowlist(allow_text)
    total = 0
    for path in sorted(files):
        if exempt(path):
            if path in entries:
                refusals.append(f"{ALLOWLIST}: {shown(path)}: under an exempt prefix; remove the entry")
            continue
        lits = literals(path, files[path])
        count = sum(lits.values())
        total += count
        allowed, pinned, _ = entries.get(path, (0, "", ""))
        if count > allowed:
            where = "" if not allowed else f" (allow-listed for {allowed}, found {count})"
            for n, label in scan(path, files[path]):  # line numbers, only on a refusal
                refusals.append(f"{shown(path)}:{n}: private-address literal ({label}){where}")
        elif count < allowed:
            refusals.append(f"{ALLOWLIST}: {shown(path)}: allow-listed for {allowed}, found "
                            f"{count}; re-pin it LOCALLY with --pin (the ratchet only shrinks)")
        elif count and digest(lits) != pinned:
            refusals.append(f"{shown(path)}: a grandfathered literal was changed or swapped for "
                            f"another (same count, different set); a re-number scrub re-pins "
                            f"it LOCALLY with --pin")
    for path in sorted(set(entries) - set(files)):
        refusals.append(f"{ALLOWLIST}: {shown(path)}: not a tracked text file; remove the entry")
    return total, refusals


def literals(path, text):
    """The file's unexcused literal multiset, as {canonical address: count}; a line
    counts when line_hits finds a private literal on it (the marker's verdict)."""
    out = {}
    for line in [path] + text.splitlines():
        if any(kind == "private" for kind, _ in line_hits(line, ())):
            for a, _ in _private(line):
                out[str(a)] = out.get(str(a), 0) + 1
    return out


def pin(files, allow_text, before):
    """(the allow-list re-pinned to the tree, refusals). It only SHRINKS, and
    measures against the PINNED set, never against whatever HEAD holds:
    `before` ({path: text}) is each listed file as it stood at the commit
    that wrote its entry's line, and is trusted only where its literal set
    still hashes to the entry's pinned digest. A path not already listed, a
    base that does not match its pin, or literals that are not a sub-multiset
    of the pinned set are refused, so a growth or swap committed first cannot
    be re-pinned. Growth is the operator's call, made by hand in a reviewed
    diff, never by this tool."""
    entries, refusals = parse_allowlist(allow_text)
    head = [line for line in allow_text.splitlines() if line.startswith("#")]
    rows = []
    for path in sorted(files):
        now = {} if exempt(path) else literals(path, files[path])
        if not now:
            continue
        if path not in entries:
            refusals.append(f"{shown(path)}: not on the allow-list; --pin never adds an entry")
            continue
        _, pinned, reason = entries[path]
        then = literals(path, before[path]) if path in before else None
        if then is None or digest(then) != pinned:
            refusals.append(f"{shown(path)}: its text where its entry was committed does not "
                            f"match its pin; --pin cannot vouch for it")
            continue
        if any(n > then.get(a, 0) for a, n in now.items()):
            refusals.append(f"{shown(path)}: holds a literal its pinned set does not; "
                            f"--pin only shrinks an entry")
            continue
        rows.append(f"{path}\t{sum(now.values())}\t{digest(now)}\t{reason}")
    return "\n".join(head + rows) + "\n", refusals


def cat_batch(root, names):
    """[bytes or None] for each object name, from ONE `git cat-file --batch`
    (it answers in input order). None for a name it cannot read (missing,
    ambiguous, not a blob, a body shorter than its header says, or any read
    when cat-file exits non-zero), for one holding a newline, which would
    split the request, and for one ending in a CR, which cat-file strips
    (`k.bin\r` would read `k.bin`)."""
    names = list(names)
    ok = [n for n in names if "\n" not in n and not n.endswith("\r")]
    if not ok:
        return [None] * len(names)
    batch = subprocess.run(["git", "-C", str(root), "cat-file", "--batch"], capture_output=True,
                           input="".join(f"{n}\n" for n in ok).encode("utf-8", "surrogateescape"))
    # Walked by offset: re-slicing the rest after each object would copy the
    # whole answer once per object.
    got, data, at = {}, batch.stdout, 0
    for n in ok:
        end = data.find(b"\n", at)
        if end < 0:
            break
        fields, at = data[at:end].split(), end + 1
        if len(fields) == 3 and fields[2].isdigit():  # any object: consume its body
            size = int(fields[2])
            body, at = data[at:at + size], at + size + 1
            if fields[1] == b"blob" and len(body) == size:
                got[n] = body
    if batch.returncode != 0:
        return [None] * len(names)
    return [got.get(n) for n in names]


def pinned_files(root, allow_text):
    """{path: text} for each listed path at the commit that last wrote its
    entry's exact line into the allow-list (pickaxe), so a later edit to
    another entry never moves this one's base. The text is what the tree
    mode reads: a symlink's target (its blob), and "" for a binary, whose
    path alone counts. An entry line no commit holds (uncommitted) is
    omitted, and --pin then refuses it."""
    git = ["git", "-C", str(root)]
    revs = {}
    for line in allow_text.splitlines():
        path = line.split("\t", 1)[0]
        if line.startswith("#") or path not in parse_allowlist(line)[0]:
            continue
        rev = subprocess.run(git + ["log", "-1", "--no-show-signature", "--format=%H",
                                    "-S", line, "--", ALLOWLIST],
                             capture_output=True, text=True).stdout.strip()
        if rev:
            revs[path] = rev
    out = {}
    for path, body in zip(revs, cat_batch(root, (f"{rev}:{path}" for path, rev in revs.items()))):
        if body is not None:
            text = decode(body)
            out[path] = "" if text is None else text
    return out


def decode(data):
    """Text, or None for a binary. A UTF-16 BOM is text (PowerShell 5.1's `>`)."""
    if data[:4] in (codecs.BOM_UTF32_LE, codecs.BOM_UTF32_BE):
        return data.decode("utf-32", "replace")
    if data[:2] in (codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE):
        return data.decode("utf-16", "replace")
    if b"\0" in data[:8192]:
        return None
    return data.decode("utf-8", "replace")


def raw_too(data):
    """Whether a blob's bytes are also read raw, as latin-1, for the denylist
    and the domain: a binary, a blob led by a UTF-16 BOM (UTF-32 LE's
    included) and any blob holding a NUL. Two bytes that look like a BOM do
    not make the rest UTF-16, and decoding them as such loses its ASCII."""
    return data[:2] in (codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE) or b"\0" in data


def file_sha(root, rel):
    """sha256 of a tracked path's bytes on disk: a symlink's target, else the file."""
    path = root / rel
    data = (os.readlink(path).encode("utf-8", "surrogateescape") if path.is_symlink()
            else path.read_bytes())
    return hashlib.sha256(data).hexdigest()


def tracked_list(root):
    """[(tag, path)] for every tracked path, from one `git ls-files -v -z`
    (a lowercase tag: assume-unchanged; `S`: skip-worktree)."""
    out = subprocess.run(["git", "-C", str(root), "ls-files", "-v", "-z"],
                         check=True, capture_output=True).stdout
    return [(e[:1].decode(), e[2:].decode("utf-8", "surrogateescape"))
            for e in out.split(b"\0") if e]


def tracked_files(root, raw=None, rels=None):
    """{path: text} for each tracked text file (`rels`: the tracked paths,
    listed once by the caller). With a `raw` dict, each read file whose
    bytes `raw_too` covers is also put there as latin-1."""
    files = {}
    for rel in [r for _, r in tracked_list(root)] if rels is None else rels:
        path = root / rel
        if not rel or path.is_symlink() or not path.is_file():
            continue
        data = path.read_bytes()
        text = decode(data)
        if text is not None:
            files[rel] = text
        if raw is not None and raw_too(data):
            raw[rel] = data.decode("latin-1")
    return files


def tracked_paths(root, binary_bytes=False, rels=None):
    """(files, missing, raw). `files` is tracked_files plus every other
    tracked PATH, which is published too: a symlink's target as its text (it
    is the blob), "" for a submodule and for a binary. With `binary_bytes`,
    `raw` holds the latin-1 bytes of every file `raw_too` covers (a binary,
    a BOM-led or NUL-holding file) so an ASCII address inside is found;
    otherwise it is empty. `missing` holds the tracked paths with nothing on
    disk (an unstaged deletion, a skip-worktree file)."""
    rels = [r for _, r in tracked_list(root)] if rels is None else rels
    raw = {}
    files, missing = tracked_files(root, raw if binary_bytes else None, rels), []
    for rel in rels:
        if not rel or rel in files:
            continue
        path = root / rel
        if path.is_symlink():
            files[rel] = os.readlink(path)
        else:
            files[rel] = ""
            if not path.exists():
                missing.append(rel)
    return files, missing, raw


def stdin_text():
    """stdin as UTF-8 whatever the locale (cp1252 on a Windows seat)."""
    return sys.stdin.buffer.read().decode("utf-8", "replace")


def check_message(text, denylist):
    """Refusals for commit message text. EVERY line is read, comment lines
    and anything below a scissors line too: under `git commit -m`
    (cleanup=whitespace) git keeps them all, and the hook cannot tell `-m`
    from the editor. The cost: `git commit -v` whose diff shows a
    grandfathered literal is refused; commit without `-v` there."""
    refusals = []
    for n, line in enumerate(text.splitlines(), 1):
        for kind, label in line_hits(line, denylist):
            refusals.append(f"commit message line {n}: {hit_text(kind, label)}")
    return refusals


def diff_path(header):
    """The `b/` path of a `+++ ` header, unquoting git's C-style quoting."""
    target = header[4:]
    if target.startswith('"') and target.endswith('"'):
        try:
            raw = codecs.escape_decode(target[1:-1].encode("utf-8"))[0]
        except ValueError:  # not git's quoting; read the path as written
            raw = target[1:-1].encode("utf-8")
        target = raw.decode("utf-8", "replace")
    return target[2:] if target.startswith("b/") else None


def parse_exceptions(text):
    """({(class, path): (count, sha256)}, refusals) from the exception file."""
    entries, refusals = {}, []
    for n, raw in enumerate(text.splitlines(), 1):
        if not raw.strip() or raw.startswith("#"):
            continue
        fields = raw.split("\t")
        if (len(fields) != 5 or fields[0] not in ("A", "B")
                or not (fields[2].isascii() and fields[2].isdigit())
                or not re.fullmatch(r"[0-9a-f]{64}", fields[3]) or not fields[4].strip()):
            refusals.append(f"{EXCEPTIONS}:{n}: not `class<TAB>path<TAB>count<TAB>sha256<TAB>"
                            f"reason` with class A or B")
            continue
        cls, path, count, sha = fields[0], fields[1], int(fields[2]), fields[3]
        if any(c in path for c in "*?[") or path.endswith("/"):
            refusals.append(f"{EXCEPTIONS}:{n}: entries are files, never globs or directories")
        elif (cls, path) in entries:
            refusals.append(f"{EXCEPTIONS}:{n}: a path listed twice for class {cls}")
        elif count == 0:
            refusals.append(f"{EXCEPTIONS}:{n}: a zero count; remove the entry")
        else:
            entries[(cls, path)] = (count, sha)
    return entries, refusals


def pin_exceptions(exc_text, sha_of):
    """(the exception file with each row's missing sha256 written, refusals). A
    row with no sha256 (four fields) gains its file's; a row whose sha256
    matches is kept; one that does not is refused, never re-pinned: a closed
    record's change is a reviewed edit of its row. No row is added or
    dropped and no count changes."""
    out, refusals = [], []
    for n, raw in enumerate(exc_text.splitlines(), 1):
        fields = raw.split("\t")
        if raw.startswith("#") or not raw.strip() or len(fields) not in (4, 5):
            out.append(raw)  # a malformed row is left for parse_exceptions to refuse
            continue
        if len(fields) == 4 and re.fullmatch(r"[0-9a-f]{64}", fields[3]):
            refusals.append(f"{EXCEPTIONS}:{n}: {shown(fields[1])}: its fourth field is a sha256 "
                            f"and its reason is missing; --pin-exceptions never moves a pin")
            out.append(raw)
            continue
        try:
            now = sha_of(fields[1])
        except OSError:
            refusals.append(f"{EXCEPTIONS}:{n}: {shown(fields[1])}: no such file to pin")
            out.append(raw)
            continue
        if len(fields) == 4:
            fields = fields[:3] + [now] + fields[3:]
        elif fields[3] != now:
            refusals.append(f"{EXCEPTIONS}:{n}: {shown(fields[1])}: the file is not the bytes "
                            f"its row pins; --pin-exceptions never moves a pin")
        out.append("\t".join(fields))
    text = "\n".join(out) + "\n"
    return text, refusals + parse_exceptions(text)[1]


def apply_exceptions(cls, hits, files, exc_text, show, sha_of=None):
    """hits: {path: [refusal, ...]} of class `cls` over `files`. The refusals
    left after the exception file's `cls` rows: a listed file at exactly its
    count passes; above it every hit is refused, below it the entry is (the
    list only shrinks); a row for an untracked path is refused. With
    `sha_of` (path -> sha256), a listed file whose bytes are not its row's
    sha256 is refused too: an edit, or a same-count swap."""
    entries, refusals = parse_exceptions(exc_text)
    listed = {p: v for (c, p), v in entries.items() if c == cls}
    for path in sorted(set(hits) | set(listed)):
        found, (allowed, sha) = hits.get(path, []), listed.get(path, (0, ""))
        if path in listed and path in files and sha_of is not None:
            try:
                same = sha_of(path) == sha
            except OSError:
                same = False
            if not same:
                refusals.append(f"{EXCEPTIONS}: {show(path)}: class {cls}: the file is not the "
                                f"bytes its row's sha256 pins (an edit or a same-count swap); a "
                                f"closed record changes only by a reviewed edit of its row")
        if path in listed and path not in files:
            refusals.append(f"{EXCEPTIONS}: {show(path)}: class {cls}: not a tracked file; "
                            f"remove the entry")
        elif len(found) < allowed:
            refusals.append(f"{EXCEPTIONS}: {show(path)}: class {cls} listed for {allowed}, "
                            f"found {len(found)}; lower or remove the entry")
        elif len(found) > allowed:
            where = f" (class {cls} listed for {allowed}, found {len(found)})" if allowed else ""
            refusals += [h + where for h in found]
    return refusals


def line_findings(text, denylist, private=True):
    """[(n, kind, label, key)] for every line_hits hit on each of text.splitlines(),
    numbered from 1; key = (kind, label, the printable ASCII of the newline-ended
    line holding it). Two readings of one file's bytes (the decoded text and the
    latin-1 raw bytes) can number its lines differently (a 0x85 byte inside a UTF-8
    character, a U+2028), but they agree on its newlines and its ASCII, so the key
    lets their findings meet."""
    owner, whole, cur = [], [], []
    for piece in text.splitlines(keepends=True):
        owner.append(len(whole))
        cur.append(piece)
        if piece.endswith("\n"):
            whole.append("".join(cur))
            cur = []
    if cur:
        whole.append("".join(cur))
    ascii_ = ["".join(ch for ch in w if " " <= ch <= "~") for w in whole]
    return [(n, kind, label, (kind, label, ascii_[i]))
            for n, (line, i) in enumerate(zip(text.splitlines(), owner), 1)
            for kind, label in line_hits(line, denylist, private)]


def merged(text_found, raw_found):
    """Every text finding, plus a raw finding only where the raw bytes hold more
    copies of its key than the text does: two hits on one line both count, a
    raw-only copy counts, and a line both readings hold counts once."""
    room = Counter(f[-1] for f in text_found)
    out = list(text_found)
    for f in raw_found:
        if room[f[-1]]:
            room[f[-1]] -= 1
        else:
            out.append(f)
    return out


def kind_hits(files, raw, kind, denylist=(), show=shown):
    """{path: [refusal]} for the `kind` hits ("denylisted" or "domain") in each
    path (line 0) and its text and raw readings, merged."""
    hits = {}
    for path in sorted(set(files) | set(raw)):
        def reading(text):
            return [f for f in line_findings(text, denylist, private=False) if f[1] == kind]
        found = [(0, k, label, None) for k, label in line_hits(path, denylist, private=False)
                 if k == kind]
        found += merged(reading(files.get(path, "")), reading(raw[path]) if path in raw else [])
        if found:
            hits[path] = [f"{show(path)}:{n}: {hit_text(kind, label)}" for n, _, label, _ in found]
    return hits


def domain_hits(files, raw=None):
    """{path: [refusal per line holding the domain]}; line 0 = the path; `raw`: the
    latin-1 bytes of the files raw_too covers (a binary's too)."""
    return kind_hits(files, raw or {}, "domain")


def denylisted_hits(files, raw, denylist):
    """{path: [refusal per denylisted address]}: the text and raw readings merged.
    Two hits of one entry on one line both count; the exception file's class-A
    counts are these merged findings, as --local-tree counts them."""
    return kind_hits(files, raw, "denylisted", denylist, lambda path: shown(path, denylist))


NOT_A_DIFF = "--diff input is not a `git diff` (no `diff --git` header); nothing was checked"


def header_path(line):
    """The new path a `diff --git`, `rename to` or `copy to` line names. An
    unrenamed file's header holds the same path twice; any other header is
    returned whole, so a literal on either side is still read."""
    for prefix in ("rename to ", "copy to "):
        if line.startswith(prefix):
            target = line[len(prefix):]
            quoted = target.startswith('"')
            return diff_path("+++ " + ('"b/' + target[1:] if quoted else "b/" + target))
    rest = line[len("diff --git "):]
    half = (len(rest) - 1) // 2
    old, new = rest[:half], rest[half + 1:]
    # git quotes both sides alike: `"a/x y" "b/x y"` as well as `a/x b/x`.
    q = 1 if rest.startswith('"') else 0
    if (rest[half:half + 1] == " " and old[q:q + 2] == "a/" and new[q:q + 2] == "b/"
            and old[q + 2:] == new[q + 2:]):
        return diff_path("+++ " + new)
    return rest


BINARY = re.compile(r'Binary files (?:/dev/null|"?a/.*) and ("?b/.*|/dev/null) differ$')


# Full ids only (40 or 64 hex): cat-file reads a short hex as a ref of that
# name before an object, and `<hex>^{blob}` dereferences the ref too.
INDEX = re.compile(r"index ([0-9a-f]{40}|[0-9a-f]{64})\.\.([0-9a-f]{40}|[0-9a-f]{64})\b")


def check_diff(text, denylist, allowlisted, read_blobs=None):
    """Refusals for the `+` lines of a `git diff -U0`, and for the paths it
    adds. Allow-listed and exempt paths skip the private check (CI's pinned
    ratchet covers them); the denylist and the private domain apply
    everywhere. A `Binary files … differ` section (a UTF-16 file, a file
    under a `binary` attribute) has no `+` lines, so its blobs are read BY
    THE IDS on its `index` line, never by its path (a path is only shown and
    matched): `read_blobs([(old id or None, new id)])` answers, in one call
    for the whole diff, [(old bytes or None, new bytes or None)]. A section
    with no `index` line of full ids, or a new blob that cannot be read, is
    refused as unchecked. Text (a BOM, or no
    NUL) is read line by line; the raw bytes `raw_too` covers, as latin-1,
    for the denylist and the domain. A denylist entry or the domain is
    refused only where the new blob holds more of it than the old, line by
    line and per channel (decoded or raw), as the `+` lines judge only what
    the push adds; an old blob that cannot be read
    counts as empty (the whole new blob is judged). The private ranges judge
    the whole new blob. With no `read_blobs`, or a new blob it cannot read,
    the section is refused as unchecked."""
    refusals, path, n, header, seen = [], None, 0, False, False
    section, exact, old_id, new_id, binaries = None, False, None, None, []
    # A pure rename, a binary file and an empty new file carry no `+++ ` line,
    # so the path is also read from the `diff --git` header and from `rename
    # to` / `copy to`, and checked at the next header or the end of the input
    # unless a `+++ ` line or `deleted file mode` settles it first.
    pending = None

    def path_refusals(p):
        return [f"{shown(p, denylist)}: {hit_text(kind, label, ' in the path')}"
                for kind, label in line_hits(p, denylist, private=not exempt(p))]

    def unchecked(p, why):
        return [f"{shown(p or '?', denylist)}: binary content not checked ({why})"]

    def blob_findings(p, data):
        """[(key, refusal)]: the decoded text's findings and the raw bytes'
        (raw_too), merged as the tree's are, so a line both readings hold
        counts once however each numbers it. The private ranges read the
        decoded text only: raw bytes are not the file's text (a UTF-16 CJK
        pair can spell an ASCII quad). Key None for a private literal (judged
        on the whole blob), else the finding's (kind, label, ASCII line): the
        old blob's count is measured against the LINE, so a new address in
        the same entry, or a new host under the domain, is a new key."""
        body = decode(data)
        text_found = line_findings(body or "", denylist,
                                   private=not (exempt(p) or p in allowlisted))
        raw_found = (line_findings(data.decode("latin-1"), denylist, private=False)
                     if raw_too(data) else [])
        return [(None if kind == "private" else key, f"{shown(p, denylist)}:{n}: {hit_text(kind, label)}")
                for n, kind, label, key in merged(text_found, raw_found)]

    def binary_refusals(p, old, new):
        if new is None:
            return unchecked(p, "its content is unreadable")
        found = blob_findings(p, new)
        now = Counter(key for key, _ in found if key is not None)
        # The old blob only lowers a keyed count: with none, it is never read.
        before = Counter(key for key, _ in blob_findings(p, old or b"")) if now else Counter()
        return [r for key, r in found if key is None or now[key] > before[key]]

    for line in text.splitlines():
        if line.startswith("diff --git "):
            if pending is not None:
                refusals += path_refusals(pending)
            header, path, seen, old_id, new_id = True, None, True, None, None
            pending = section = header_path(line)
            exact = section != line[len("diff --git "):]
        elif not seen and line.startswith("+") and not line.startswith("+++ "):
            # Added lines with no `git diff` header would go unchecked.
            return [NOT_A_DIFF]
        elif header and line.startswith(("rename to ", "copy to ")):
            pending = section = header_path(line)
            exact = True
        elif header and INDEX.match(line):
            # The ids are trusted as given: the pre-push hook makes this diff
            # itself (`--full-index`). An old id of all zeros: no old blob.
            # Reading by id, never by path, means no spelling of a path (a
            # trailing CR, invalid UTF-8) can name another file's blob.
            oid, nid = INDEX.match(line).groups()
            old_id = oid if oid.strip("0") else None
            new_id = nid if nid.strip("0") else None
        elif header and BINARY.match(line):
            new = BINARY.match(line).group(1)
            if new != "/dev/null":
                where = section if exact else diff_path("+++ " + new)
                if where is None or read_blobs is None:
                    refusals += unchecked(where, "nothing to read it from")
                elif new_id is None:
                    refusals += unchecked(where, "no blob id to read it by")
                else:
                    binaries.append((where, old_id, new_id))
        elif header and line.startswith("deleted file mode"):
            pending = None
        elif header and line.startswith("+++ "):
            pending = None
            path = diff_path(line)
            if path is not None:
                refusals += path_refusals(path)
        elif line.startswith("@@"):
            header = False
            m = re.match(r"@@ -\S+ \+(\d+)", line, re.ASCII)
            n = int(m.group(1)) if m else 0
        elif line.startswith("+") and path is not None:
            for kind, label in line_hits(line[1:], denylist,
                                         private=not (exempt(path) or path in allowlisted)):
                refusals.append(f"{shown(path, denylist)}:{n}: {hit_text(kind, label)}")
            n += 1
    if pending is not None:
        refusals += path_refusals(pending)
    if binaries:
        got = list(read_blobs([(o, n) for _, o, n in binaries]))
        got += [(None, None)] * (len(binaries) - len(got))  # a short answer: unreadable
        for (p, _, _), (old, new) in zip(binaries, got):
            refusals += binary_refusals(p, old, new)
    # An empty input is no diff either: a caller that piped nothing must not
    # read the exit code as a check (the pre-push hook skips a range with no
    # change itself, so it never sends one).
    return refusals if seen else [NOT_A_DIFF]


# --- self-test ---------------------------------------------------------------
# Fixture addresses are assembled, never written as literals, so this file
# needs no allow-list entry and no marker of its own (the tree mode reads it).

def q(a, b, c, d, sep="."):
    return sep.join(str(x) for x in (a, b, c, d))


def octs(*parts):
    return ", ".join(str(p) for p in parts)


H = q(192, 168, 1, 2)
# (name, line, refused?)
LINE_CASES = [
    ("plain quad", f"host {H} up", True),
    ("quad with port", f"{H}:22", True),
    ("quad in a URL", f"http://{H}:8000/v1", True),
    ("user@quad", f"ssh dustin@{H}", True),
    ("10/8", q(10, 1, 2, 3), True),
    ("172.16/12 low edge", q(172, 16, 0, 1), True),
    ("172.16/12 high edge", q(172, 31, 255, 254), True),
    ("CIDR", q(10, 0, 0, 0) + "/8", True),
    ("netstat port suffix", f"tcp4 0 0 {H}.22 *.* LISTEN", True),
    ("netstat port suffix, 5 digits", f"{H}.51234 ESTABLISHED", True),
    ("zero-padded octets", q("192", "168", "001", "002"), True),
    ("leading-zero first octet", q("010", 0, 0, 1), True),
    ("regex-escaped dots", q(192, 168, 1, 21, sep="\\."), True),
    ("reverse DNS", q(2, 1, 168, 192) + ".in-addr.arpa", True),
    ("reverse DNS, dig record", q(9, 1, 168, 192) + ".IN-ADDR.ARPA.\tIN\tPTR odin.", True),
    ("dashed hostname", "ip-" + q(10, 0, 0, 1, sep="-") + ".internal", True),
    ("dashed nip.io name", q(192, 168, 1, 9, sep="-") + ".nip.io", True),
    ("bracketed octets", f"SocketAddr::from(([{octs(10, 0, 0, 7)}], 40001))", True),
    ("Ipv4Addr::new", f"Ipv4Addr::new({octs(192, 168, 1, 9)})", True),
    ("Ipv4Addr::new, u8 suffix", f"Ipv4Addr::new({octs('10u8', 0, 0, 1)})", True),
    ("Ipv4Addr::from, u8 suffix", f"Ipv4Addr::from([{octs('10_u8', 0, 0, 1)}])", True),
    ("hex octets", f"Ipv4Addr::new({octs('0x0a', 0, 0, 1)})", True),
    ("C struct initializer", f"in_addr a = {{ {octs(10, 0, 0, 1)} }};", True),
    ("Go net.IPv4", f"net.IPv4({octs(192, 168, 1, 1)})", True),
    ("Ipv6Addr::new link-local", f"Ipv6Addr::new({octs('0xfe80', 0, 0, 0, 0, 0, 0, 1)})", True),
    ("Ipv6Addr::new ULA", f"Ipv6Addr::new({octs('0xfd00', 0, 0, 0, 0, 0, 0, 1)})", True),
    ("CGNAT", q(100, 64, 0, 1), True),
    ("CGNAT high edge", q(100, 127, 255, 1), True),
    ("IPv4 link-local", q(169, 254, 169, 254), True),
    ("ULA", "fd" + "00::1", True),
    ("ULA CIDR", "fd" + "52:6197::/48", True),
    ("ULA fc half", "fc" + "00::/7", True),
    ("IPv6 link-local", "fe" + "80::1%en0", True),
    ("IPv6 link-local bracketed", "[fe" + "80::1]:22", True),
    ("IPv6 after key:", "listen_addr:fe" + "80::1%en0", True),
    ("IPv6 after ip:", "ip:fd" + "00::1", True),
    ("IPv4-mapped dotted", "::ffff:" + H, True),
    ("IPv4-mapped hex", "::ffff:c0a8:" + "102", True),
    ("quad after a letter", "addr=" + H, True),
    ("two on one line both refused", f"{H} -> {q(10, 0, 0, 9)}", True),
    ("public address", q(8, 8, 8, 8), False),
    ("public reverse DNS", q(8, 8, 8, 8) + ".in-addr.arpa", False),
    ("loopback", q(127, 0, 0, 1) + ":8645", False),
    ("documentation range 1", q(192, 0, 2, 9), False),
    ("documentation range 2", q(198, 51, 100, 7), False),
    ("documentation range 3", q(203, 0, 113, 1), False),
    ("172.32 is public", q(172, 32, 0, 1), False),
    ("172.15 is public", q(172, 15, 0, 1), False),
    ("100.128 is public", q(100, 128, 0, 1), False),
    ("wildcard", q(0, 0, 0, 0) + ":8645", False),
    ("IPv6 documentation", "[2001:db" + "8::1]", False),
    ("IPv6 loopback", "[::1]:8645", False),
    ("ULA-looking group inside a longer address", "2001:db8:0:0:fd" + "00::1", False),
    ("ULA-looking tail after a non-address hex run", "12345:fd" + "00::1", False),
    ("quad inside a longer version", "1." + q(10, 0, 0, 1) + ".5", False),
    ("six-part version", q(10, 0, 0, 1) + ".5.6", False),
    ("a longer number (last octet over 255)", q(10, 0, 0, 1) + "234", False),
    ("octet over 255", q(10, 0, 0, 256), False),
    ("bracketed octet over 255", f"[{octs(10, 0, 0, 300)}]", False),
    ("two-part range shorthand", "192.168/16 and 10/8", False),
    ("a date", "2026-10-15", False),
    ("unbracketed number list", "0usize, 10, 0, 0, 1, 16_383", False),
    ("five-element array", f"[{octs(10, 0, 0, 1, 5)}]", False),
    ("a clock time", "12:34:56", False),
    ("hex with colons that is not IPv6", "fd:ab:cd", False),
    ("a sha", "fd00aa11bb22cc33dd44ee55ff6600112233445566", False),
    ("marker on the line", f"\"{H}\", // {MARKER}", False),
]


def self_test():
    failures = rows = 0

    def row(ok, name, detail=""):
        nonlocal failures, rows
        rows += 1
        failures += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {name}{detail}")

    for name, line, refused in LINE_CASES:
        got = bool(private_hits(line))
        row(got == refused, f"{name}: {'refused' if refused else 'passes'}")
    row(len(private_hits(f"{H} -> {q(10, 0, 0, 9)}")) == 2, "two literals on a line: two hits")

    # The marker excuses its own line only.
    files = {"a.rs": f"// {MARKER}\nlet x = \"{H}\";\n"}
    row(bool(check_files(files, "")[1]), "marker on the line above: refused")

    # Output never echoes the literal, in a line or in a path.
    _, refs = check_files({"a.rs": f"x {H}\n"}, "")
    row(refs == ["a.rs:1: private-address literal (192.168/16)"] and H not in refs[0],
        "refusal names path:line and range, not the literal")
    _, refs = check_files({f"logs/{H}.log": "clean\n"}, "")
    row(len(refs) == 1 and H not in refs[0] and ":0:" in refs[0],
        "a literal in a path: refused, the path redacted")
    _, refs = check_files({f"logs/{H}.log": f"{H}\n"}, "")
    row(len(refs) == 2 and not any(H in r for r in refs), "a literal in a path and its text: redacted")

    # The pinned ratchet.
    two = {"e.txt": f"{H}\n{H}\n"}
    seed = f"e.txt\t2\t{digest(literals('e.txt', two['e.txt']))}\tevidence\n"
    pinned, refs = pin(two, seed, two)
    row(pinned == seed and not refs, "--pin of an unchanged file: the same entry")
    row(not check_files(two, pinned)[1], "allow-listed at its pinned count and set: passes")
    row(H not in pinned, "the allow-list pins no literal")
    row(bool(check_files({"e.txt": f"{H}\n{H}\n{H}\n"}, pinned)[1]),
        "one more than allow-listed: refused")
    row(any("allow-listed for 2, found 1" in r for r in check_files({"e.txt": f"{H}\n"}, pinned)[1]),
        "fewer than allow-listed: refused (re-pin)")
    swapped = {"e.txt": f"{H}\n{q(10, 9, 9, 9)}\n"}
    refs = check_files(swapped, pinned)[1]
    row(any("swapped" in r for r in refs) and not any(q(10, 9, 9, 9) in r for r in refs),
        "same count, a literal swapped: refused, nothing printed")
    marked = {"e.txt": f"{H}\n{H}\n{q(10, 9, 9, 9)} {MARKER}\n"}
    row(not check_files(marked, pinned)[1], "a marked line beside pinned literals: passes")
    row(not check_files({"e.txt": "none\n"}, "")[1], "clean file, no entry: passes")
    row(any("not a tracked" in r for r in check_files({}, "gone.txt\t1\t" + "0" * 16 + "\tx\n")[1]),
        "entry for an absent file: refused")
    row(any("zero count" in r for r in check_files(two, "e.txt\t0\t" + "0" * 16 + "\tx\n")[1]),
        "zero count: refused")
    row(any("never globs" in r for r in check_files(two, pinned + "docs/*\t2\t" + "0" * 16 + "\tx\n")[1]),
        "glob entry: refused")
    row(any("<TAB>reason" in r for r in check_files(two, "e.txt\t2\t" + "0" * 16 + "\t \n")[1]),
        "entry with a blank reason: refused")
    row(any("<TAB>reason" in r for r in check_files(two, "e.txt\t²\t" + "0" * 16 + "\tx\n")[1]),
        "non-ASCII digit count: refused, no crash")
    row(any("listed twice" in r for r in check_files(two, pinned + pinned.splitlines()[-1] + "\n")[1]),
        "duplicate entry: refused")
    new = {"docs/r/new.txt": f"{H}\n", "docs/r/old.txt": f"{H}\n"}
    old = {"docs/r/old.txt": f"{H}\n"}
    old_entry = f"docs/r/old.txt\t1\t{digest(literals('docs/r/old.txt', old['docs/r/old.txt']))}\tx\n"
    row(bool(check_files(new, old_entry)[1]), "a NEW file beside a grandfathered one: refused")
    row(not check_files({"third_party/x/a.rs": f"{H}\n"}, "")[1], "third_party/<project>/: exempt")
    row(bool(check_files({"third_party/x.patch": f"+{H}\n"}, "")[1]),
        "a project-authored file directly under third_party/: refused")
    row(pin({"e.txt": "x\n"}, "# head\n" + seed, two) == ("# head\n", []),
        "--pin keeps the header, drops a scrubbed file")
    one = {"e.txt": f"{H}\n"}
    shrunk, refs = pin(one, seed, two)
    row(not refs and "\t1\t" in shrunk and "\tevidence" in shrunk and not check_files(one, shrunk)[1],
        "--pin after a removal: lower count, new digest, reason kept, tree passes")
    row(any("never adds" in r for r in pin(two, "", two)[1]), "--pin refuses to add an entry")
    swap = {"e.txt": f"{q(10, 9, 9, 9)}\n"}
    refs = pin(swap, seed, two)[1]
    row(any("only shrinks" in r for r in refs) and not any(q(10, 9, 9, 9) in r for r in refs),
        "--pin refuses a swap hidden by a lower count, nothing printed")
    grown = {"e.txt": f"{H}\n{H}\n{H}\n"}
    row(any("only shrinks" in r for r in pin(grown, seed, two)[1]), "--pin refuses a raised count")
    # Committed first, then re-pinned: the base is the file where the list was
    # last committed, and it must still hash to its pin.
    row(any("does not match its pin" in r for r in pin(grown, seed, grown)[1]),
        "--pin refuses a growth committed before the re-pin")
    row(any("does not match its pin" in r for r in pin(swap, seed, swap)[1]),
        "--pin refuses a swap committed before the re-pin")
    row(any("does not match its pin" in r for r in pin(one, seed, {})[1]),
        "--pin refuses an entry with no committed base")

    # The commit message arm.
    deny = [ipaddress.ip_network(q(203, 0, 113, 0) + "/24")]
    row(bool(check_message(f"fix: x\n\nseen at {H}\n", [])), "message with a literal: refused")
    row(bool(check_message(f"fix: x\n\n#590 moved to {H}\n", [])),
        "message `#` line (kept by -m): refused")
    row(bool(check_message("fix: x\n\n# ------------------------ >8 ------------------------\n"
                           f"{H}\n", [])), "a literal below a scissors line (kept by -m): refused")
    row(not check_message(f"fix: x\n\n{H} {MARKER}\n", []), "message line with the marker: passes")
    # Class (B): the private domain, built from its labels here too.
    seat = f"user@host.{PRIVATE_DOMAIN}:22"
    refs = check_message(f"fix: x\n\nssh {seat}\n", [])
    row(refs == ["commit message line 3: the private domain"] and PRIVATE_DOMAIN not in refs[0],
        "message with the private domain: refused, the name not printed")
    row(bool(check_message(f"fix: x\n\nhost.{PRIVATE_DOMAIN.upper()} {MARKER}\n", [])),
        "message with the private domain in capitals, marker or not: refused")
    tail = PRIVATE_DOMAIN.split(".", 1)[1]
    for name, near in [("only its last label", f"host.{tail}"),
                       ("a longer first label", f"host.x{PRIVATE_DOMAIN}"),
                       ("a longer last label", f"host.{PRIVATE_DOMAIN}x"),
                       ("the seat's bare name", "user@host:22")]:
        row(not check_message(f"fix: x\n\nssh {near}\n", []),
            f"message near miss, {name}: passes")
    msg = check_message(f"fix: x\n\nrelay {q(203, 0, 113, 50)}\n", deny)
    row(msg == ["commit message line 3: denylisted address (entry 1)"],
        "message with a denylisted public address: refused, entry not literal")
    # An IPv6 entry (documentation range): a hit inside it, any case or
    # bracketed with a port, is refused; the next /48 passes.
    v6 = [ipaddress.ip_network("2001:db" + "8:1::/48")]
    for name, line in [("plain", "relay 2001:db" + "8:1::5"),
                       ("bracketed with a port", "relay [2001:db" + "8:1::5]:443"),
                       ("upper case", "relay 2001:DB" + "8:1::5")]:
        row(check_message(f"fix: x\n\n{line}\n", v6)
            == ["commit message line 3: denylisted address (entry 1)"],
            f"message with an address in an IPv6 denylist entry, {name}: refused")
    row(not check_message("fix: x\n\nrelay 2001:db" + "8:2::5\n", v6),
        "message with an address outside the IPv6 entry: passes")

    # The pre-push diff arm. `blobs` stands in for the one batched read.
    def blobs(new, old=None):
        return lambda reqs: [(old, new) for _ in reqs]

    diff = (f"diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,0 +5,3 @@\n"
            f"+ok\n+x {H}\n")
    row(check_diff(diff, [], set()) == ["a.rs:6: private-address literal (192.168/16)"],
        "diff: an added literal refused at its new line number")
    row(not check_diff(diff.replace("+x", "-x"), [], set()), "diff: a removed literal passes")
    row(not check_diff(diff, [], {"a.rs"}), "diff: an allow-listed path is left to CI's pin")
    pub = diff.replace(H, q(203, 0, 113, 9))
    row(bool(check_diff(pub, deny, {"a.rs"})), "diff: a denylisted address refused even allow-listed")
    refs = check_diff(pub.replace("b/a.rs", f"b/{q(203, 0, 113, 9)}.rs"), deny, set())
    row(len(refs) == 2 and "in the path (entry 1)" in refs[0]
        and not any(q(203, 0, 113, 9) in r for r in refs),
        "diff: a denylisted address in the path refused, and printed redacted")
    dom = diff.replace(f"+x {H}\n", f"+host = \"host.{PRIVATE_DOMAIN}\"\n")
    row(check_diff(dom, [], {"a.rs"}) == ["a.rs:6: the private domain"],
        "diff: the private domain refused at its line, allow-listed or not")
    row(bool(check_diff(dom.replace("b/a.rs", "b/third_party/x/a.rs"), [], set())),
        "diff: the private domain refused under an exempt prefix")
    row(not check_diff(dom.replace("+host", "-host"), [], set()), "diff: a removed private domain passes")
    row(not check_diff(dom.replace(f"host.{PRIVATE_DOMAIN}", "host"), [], set()),
        "diff: the seat's bare name passes")
    refs = check_diff(diff.replace("b/a.rs", f"b/logs/host.{PRIVATE_DOMAIN}.txt")
                      .replace(f"+x {H}\n", ""), [], set())
    row(len(refs) == 1 and PRIVATE_DOMAIN not in refs[0].lower(),
        "diff: the private domain in a path: refused, redacted")
    # No `+++ ` line: a pure rename, a binary file, an empty new file. Each
    # kind of value in the new path is refused, redacted; leaving it passes.
    infra9 = q(203, 0, 113, 9)
    for kind, dp, value in [("the private domain", f"logs/host.{PRIVATE_DOMAIN}.txt", PRIVATE_DOMAIN),
                            ("a private literal", f"logs/{H}.txt", H),
                            ("a denylisted address", f"logs/{infra9}.txt", infra9)]:
        for name, text in [
                ("a pure rename into it", f"diff --git a/a.txt b/{dp}\nsimilarity index 100%\n"
                                          f"rename from a.txt\nrename to {dp}\n"),
                ("a binary file", f"diff --git a/{dp} b/{dp}\nnew file mode 100644\n"
                                  f"index {'0' * 40}..{'2' * 40}\n"
                                  f"Binary files /dev/null and b/{dp} differ\n"),
                ("an empty new file", f"diff --git a/{dp} b/{dp}\nnew file mode 100644\n")]:
            refs = check_diff(text + diff.replace(f"+x {H}\n", ""), deny, set(), blobs(b"\0"))
            row(len(refs) == 1 and value.lower() not in refs[0].lower(),
                f"diff: {kind} in the path of {name}: refused, redacted")
        for name, text in [
                ("a rename out of it", f"diff --git a/{dp} b/a.txt\nsimilarity index 100%\n"
                                       f"rename from {dp}\nrename to a.txt\n"),
                ("a deleted file", f"diff --git a/{dp} b/{dp}\ndeleted file mode 100644\n")]:
            row(check_diff(text, deny, set()) == [], f"diff: {kind} left by {name}: passes")
    # A `Binary files` section's new blob: a UTF-16 file and a text file under
    # a `binary` attribute are read like added lines; a true binary is read as
    # latin-1 for the denylist and the domain; with nothing to read it from,
    # the section is refused as unchecked.
    def binsec(p, new=True):
        return (f"diff --git a/{p} b/{p}\n" + ("new file mode 100644\n" if new else "")
                + f"index {('0' if new else '1') * 40}..{'2' * 40}\n"
                + f"Binary files {'/dev/null' if new else 'a/' + p} and b/{p} differ\n")
    held = f"relay {infra9}\nhost {H}\nssh host.{PRIVATE_DOMAIN}\n"
    for name, p, blob in [("a UTF-16 file", "logs/w.txt", held.encode("utf-16")),
                          ("a file under a binary attribute", "keys/k.bin", held.encode())]:
        refs = check_diff(binsec(p), deny, set(), blobs(blob))
        row(sorted(r.split(": ", 1)[1] for r in refs)
            == ["denylisted address (entry 1)", "private-address literal (192.168/16)", "the private domain"]
            and not any(v in "".join(refs).lower() for v in (infra9, H, PRIVATE_DOMAIN)),
            f"diff: {name} in a binary section: each value refused, redacted")
    refs = check_diff(binsec("logs/w32.txt"), deny, set(), blobs(held.encode("utf-32")))
    row(sorted(r.split(": ", 1)[1] for r in refs)
        == ["denylisted address (entry 1)", "private-address literal (192.168/16)", "the private domain"],
        "diff: a UTF-32 file in a binary section: each value refused")
    # One table of lines through every mode (owed t13/120): a message, a diff's added line, a
    # binary section's text blob and the tree (check_files, denylisted_hits, domain_hits), read
    # as text alone and as a file whose late NUL puts it in both readings, merged, must give
    # each line the same hits, counted, in the same words.
    def flat(hits):
        return [r for hs in hits.values() for r in hs]

    def kinds(refusals):
        return sorted(m.group(0) for r in refusals for m in re.finditer(
            r"private-address literal \([^)]*\)|denylisted address \(entry \d+\)|the private domain", r))
    pw, dw, mw = "private-address literal (192.168/16)", "denylisted address (entry 1)", "the private domain"
    for name, line, want in [("a clean line", "ok\n", []),
                             ("a private literal", f"x {H}\n", [pw]),
                             ("a marked private literal", f"x {H} {MARKER}\n", []),
                             ("two private literals", f"x {H} {H}\n", [pw, pw]),
                             ("a denylisted address", f"relay {infra9}\n", [dw]),
                             ("two of one denylisted entry", f"relay {infra9} via {infra9}\n", [dw, dw]),
                             ("the private domain", f"ssh host.{PRIVATE_DOMAIN}\n", [mw]),
                             ("the private domain twice", f"a.{PRIVATE_DOMAIN} b.{PRIVATE_DOMAIN}\n", [mw]),
                             ("a marked denylisted address", f"relay {infra9} {MARKER}\n", [dw]),
                             ("the private domain marked", f"ssh host.{PRIVATE_DOMAIN} {MARKER}\n", [mw]),
                             ("all three", f"{H} {infra9} host.{PRIVATE_DOMAIN}\n", sorted([dw, mw, pw]))]:
        got = {"message": kinds(check_message(line, deny)),
               "diff": kinds(check_diff("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n"
                                        f"@@ -1,0 +1,1 @@\n+{line}", deny, set())),
               "binary": kinds(check_diff(binsec("logs/w.txt"), deny, set(), blobs(line.encode("utf-16")))),
               "tree": kinds(check_files({"a.rs": line}, "")[1] + flat(denylisted_hits({"a.rs": line}, {}, deny))
                             + flat(domain_hits({"a.rs": line})))}
        data = line.encode() + b"." * 8192 + b"\0"  # text decoded (no NUL in 8 KiB) and raw read
        both, raw = {"a.txt": decode(data)}, {"a.txt": data.decode("latin-1")} if raw_too(data) else {}
        got["tree, both readings"] = kinds(check_files(both, "")[1] + flat(denylisted_hits(both, raw, deny))
                                           + flat(domain_hits(both, raw)))
        same = all(g == want for g in got.values())
        row(same, f"one line through every mode, {name}: {', '.join(want) or 'passes'}",
            "" if same else f" (got {got})")
    # ARPA folds case in ASCII only: a dotless i is not the reverse-DNS suffix in the
    # decoded text, as it cannot be in the raw bytes, so the two readings agree.
    rev = q(9, 1, 168, 192)
    dotless = f"{rev}.ın-addr.arpa"
    row(private_hits(f"{rev}.in-addr.arpa") == ["192.168/16"] and private_hits(dotless) == []
        and line_hits(dotless, [], True) == line_hits(dotless.encode().decode("latin-1"), [], True),
        "reverse DNS spelled with a dotless i: not read as reverse, as in its raw bytes (ASCII case folding)")
    refs = check_diff(binsec("a.mp1"), deny, set(), blobs(b"\xff\xfe\x01\0" + f"relay {infra9}\n".encode()))
    row(any("denylisted address (entry 1)" in r for r in refs),
        "diff: a binary whose first bytes look like a BOM: its raw bytes read too")
    refs = check_diff(binsec("a.mp2"), deny, set(), blobs(b"\xff\xfe" + f"relay {infra9}\n".encode()))
    row(any("denylisted address (entry 1)" in r for r in refs),
        "diff: BOM-looking bytes, then ASCII with no NUL: its raw bytes read too")
    # U+3031 U+312E U+322E U+332E are, as UTF-16LE bytes, an ASCII quad in 10/8;
    # the newline's NUL makes the blob one `raw_too` reads.
    cjk = codecs.BOM_UTF16_LE + "\u3031\u312e\u322e\u332e\n".encode("utf-16-le")
    row(bool(private_hits(cjk.decode("latin-1"))) and check_diff(binsec("cjk.txt"), deny, set(), blobs(cjk)) == [],
        "diff: a UTF-16 file whose raw bytes spell a private quad: passes (decoded text only)")
    true_bin = b"\0" + held.encode()
    refs = check_diff(binsec("a.png"), deny, set(), blobs(true_bin))
    row(sorted(r.split(": ", 1)[1] for r in refs) == ["denylisted address (entry 1)", "the private domain"],
        "diff: a true binary: the denylist and the domain read as latin-1, not the private ranges")
    row(check_diff(binsec("a.png"), deny, set(), blobs(b"\0\x89PNG")) == [],
        "diff: a clean binary passes")
    row(check_diff(f"diff --git a/a.png b/a.png\ndeleted file mode 100644\n"
                   f"Binary files a/a.png and /dev/null differ\n", deny, set()) == [],
        "diff: a deleted binary passes, nothing to read")
    refs = check_diff(binsec("a.png"), deny, set())
    row(len(refs) == 1 and "not checked (nothing to read" in refs[0],
        "diff: a binary section with nothing to read it from: refused")
    refs = check_diff(binsec("a.png"), deny, set(), blobs(None))
    row(len(refs) == 1 and "unreadable" in refs[0], "diff: a binary section whose blob is unreadable: refused")
    row(check_diff(binsec("w.txt", new=False), deny, {"w.txt"}, blobs(f"host {H}\n".encode("utf-16"))) == [],
        "diff: a UTF-16 file allow-listed: its private literal is left to CI")
    # An edited binary section is judged on what the push adds: a denylist
    # entry or the domain refused only where the new blob holds more of it.
    kept = f"relay {infra9}\nssh host.{PRIVATE_DOMAIN}\n"
    u16 = lambda t: t.encode("utf-16")
    row(check_diff(binsec("w.txt", new=False), deny, set(), blobs(u16(kept + "more\n"), u16(kept))) == [],
        "diff: an edited binary section that adds no value: passes")
    refs = check_diff(binsec("w.txt", new=False), deny, set(),
                      blobs(u16(kept + f"relay {infra9}\n"), u16(kept)))
    row({r.split(": ", 1)[1] for r in refs} == {"denylisted address (entry 1)"},
        "diff: an edited binary section that adds one denylisted address: refused, the domain not")
    deny2 = deny + [ipaddress.ip_network(q(198, 51, 100, 0) + "/24")]
    refs = check_diff(binsec("w.txt", new=False), deny2, set(),
                      blobs(u16(f"relay {q(198, 51, 100, 9)}\n"), u16(f"relay {infra9}\n")))
    row({r.split(": ", 1)[1] for r in refs} == {"denylisted address (entry 2)"},
        "diff: a binary section that swaps entry 1 for entry 2: entry 2 refused")
    refs = check_diff(binsec("w.txt", new=False), deny, set(),
                      blobs(u16(f"relay {q(203, 0, 113, 10)}\n"), u16(f"relay {infra9}\n")))
    row({r.split(": ", 1)[1] for r in refs} == {"denylisted address (entry 1)"},
        "diff: a binary section that swaps an address for another in the same entry: refused")
    refs = check_diff(binsec("w.txt", new=False), deny, set(),
                      blobs(u16(f"ssh other.{PRIVATE_DOMAIN}\n"), u16(f"ssh host.{PRIVATE_DOMAIN}\n")))
    row({r.split(": ", 1)[1] for r in refs} == {"the private domain"},
        "diff: a binary section that swaps a host under the domain for another: refused")
    refs = check_diff(binsec("w.txt", new=False), deny, set(), blobs(u16(f"host {H}\nmore\n"), u16(f"host {H}\n")))
    row([r.split(": ", 1)[1] for r in refs] == ["private-address literal (192.168/16)"],
        "diff: an edited binary section keeps a private literal: refused (the whole blob)")
    refs = check_diff(binsec("w.txt", new=False), deny, set(), blobs(u16(kept), None))
    row(sorted(r.split(": ", 1)[1] for r in refs) == ["denylisted address (entry 1)", "the private domain"],
        "diff: an old blob that cannot be read: the whole new blob is judged")
    late_nul = b"x" * 8192 + b"\0\n"
    refs = check_diff(binsec("k.bin", new=False), deny, set(),
                      blobs(f"relay {infra9}\nrelay {infra9}\n".encode(), late_nul + f"relay {infra9}\n".encode()))
    row({r.split(": ", 1)[1] for r in refs} == {"denylisted address (entry 1)"},
        "diff: a late-NUL old blob's twice-read line covers no second copy in the new blob")
    seat2 = f"ssh host.{PRIVATE_DOMAIN}\n"
    refs = check_diff(binsec("k.bin", new=False), deny, set(), blobs((seat2 * 2).encode(), late_nul + seat2.encode()))
    row({r.split(": ", 1)[1] for r in refs} == {"the private domain"},
        "diff: the same for the domain: a twice-read line covers no second copy")
    # The old blob is named by its `index` line (all zeros: none), and every
    # section is read in ONE call.
    calls = []
    two = (f"diff --git a/x.bin b/x.bin\nindex {'ab' * 20}..{'cd' * 20} 100644\n"
           f"Binary files a/x.bin and b/x.bin differ\n"
           f"diff --git a/y.bin b/y.bin\nnew file mode 100644\nindex {'0' * 40}..{'ef' * 20}\n"
           f"Binary files /dev/null and b/y.bin differ\n")
    row(check_diff(two, deny, set(), lambda reqs: calls.append(reqs) or [(None, b"\0")] * len(reqs)) == []
        and calls == [[("ab" * 20, "cd" * 20), (None, "ef" * 20)]],
        "diff: binary sections read in one call, old and new blobs by their index line's ids")
    nodex = "diff --git a/z.bin b/z.bin\nnew file mode 100644\nBinary files /dev/null and b/z.bin differ\n"
    refs = check_diff(nodex, deny, set(), blobs(b"\0"))
    row(len(refs) == 1 and "no blob id to read it by" in refs[0],
        "diff: a binary section with no index line: refused as unchecked")
    short_ids = ("diff --git a/s.bin b/s.bin\nnew file mode 100644\nindex 0000000..abcdef1\n"
                 "Binary files /dev/null and b/s.bin differ\n")
    refs = check_diff(short_ids, deny, set(), blobs(b"\0"))
    row(len(refs) == 1 and "no blob id to read it by" in refs[0],
        "diff: a binary section with short index ids: refused as unchecked")

    class Unread(bytes):
        def __getitem__(self, k):
            raise AssertionError("the old blob was read")
    try:
        quiet = check_diff(binsec("k.bin", new=False), deny, set(), blobs(b"\0clean\n", Unread(b"\0old\n"))) == []
    except AssertionError:
        quiet = False
    row(quiet, "diff: an edited binary section whose new blob holds no keyed value: its old blob is not read")
    # cat_batch fails closed: a name ending in a CR is unreadable (cat-file
    # would strip it and read the sibling), and so is every read when the
    # body is shorter than its header or cat-file exits non-zero.
    real_run = subprocess.run
    try:
        subprocess.run = lambda *a, **k: subprocess.CompletedProcess(a, 0, b"%s blob 9\nabc" % (b"0" * 40), b"")
        short = cat_batch(".", ["x"])
        subprocess.run = lambda *a, **k: subprocess.CompletedProcess(a, 128, b"%s blob 3\nabc\n" % (b"0" * 40), b"")
        died = cat_batch(".", ["x"])
        # Two objects answer, as cat-file would for `x` and for `HEAD:k.bin`
        # (the CR stripped): without the guard the CR name reads the sibling.
        subprocess.run = lambda *a, **k: subprocess.CompletedProcess(
            a, 0, b"%s blob 3\nabc\n%s blob 5\nclean\n" % (b"0" * 40, b"1" * 40), b"")
        whole = cat_batch(".", ["x", "HEAD:k.bin\r"])

        class Cut(bytes):  # records every copy of the rest of the answer
            seen = []

            def __getitem__(self, k):
                if isinstance(k, slice) and k.stop is None:
                    Cut.seen.append(k)
                return bytes.__getitem__(self, k)

            def partition(self, sep):
                Cut.seen.append("partition")
                return bytes.partition(self, sep)
        subprocess.run = lambda *a, **k: subprocess.CompletedProcess(
            a, 0, Cut(b"%s blob 3\nabc\n%s blob 5\nclean\n" % (b"0" * 40, b"1" * 40)), b"")
        walked = cat_batch(".", ["x", "y"])
    finally:
        subprocess.run = real_run
    row(walked == [b"abc", b"clean"] and not Cut.seen,
        "cat_batch walks its answer by offset: the rest is never copied")
    row(short == [None] and died == [None] and whole == [b"abc", None],
        "cat_batch: a short body, a failed cat-file and a name ending in a CR read as unreadable")
    calls = []
    refs = check_diff("diff --git \"a/k\\351.bin\" \"b/k\\351.bin\"\nnew file mode 100644\n"
                      f"index {'0' * 40}..{'e9' * 20}\n"
                      "Binary files /dev/null and \"b/k\\351.bin\" differ\n", deny, set(),
                      lambda reqs: calls.append(reqs) or [(None, f"relay {infra9}\n".encode())] * len(reqs))
    row(calls == [[(None, "e9" * 20)]] and any("denylisted" in r for r in refs),
        "diff: a binary path that is not valid UTF-8 is read by its id, never by its path")
    refs = check_diff(two, deny, set(), lambda reqs: [(None, b"\0")])
    row(len(refs) == 1 and "y.bin: binary content not checked" in refs[0],
        "diff: a reader that answers short: the section left over is refused as unchecked")

    # git quotes a path with a space: the header is unquoted, and an exempt
    # prefix stays exempt.
    qh = f'diff --git "a/third_party/x/{H} y.bin" "b/third_party/x/{H} y.bin"\n'
    row(header_path(qh.rstrip("\n")) == f"third_party/x/{H} y.bin",
        "diff: a quoted `diff --git` header names its unquoted path")
    row(check_diff(qh + "new file mode 100644\n", [], set()) == [],
        "diff: a quoted binary path under an exempt prefix: left to CI")
    row(not check_diff(diff.replace("b/a.rs", "/dev/null"), [], set()), "diff: a deleted file passes")
    row(check_diff("", [], set()) == [NOT_A_DIFF], "diff: an empty input is refused, nothing was checked")
    row(check_diff(" \n\n", [], set()) == [NOT_A_DIFF], "diff: a whitespace-only input is refused")
    row(bool(check_diff(f"--- a\n+++ b\n@@ -0,0 +1 @@\n+x {H}\n", [], set())),
        "diff: a plain (non-git) diff is refused, not read as empty")
    sql = diff.replace("+ok\n", "--- old note\n+++ x\n")
    row(check_diff(sql, [], set()) == ["a.rs:6: private-address literal (192.168/16)"],
        "diff: a `-- `/`++ ` content pair inside a hunk is not a file header")
    plusplus = diff.replace("+ok\n", "+++ not a header\n")
    row(check_diff(plusplus, [], set()) == ["a.rs:6: private-address literal (192.168/16)"],
        "diff: an added `++` content line is not a header")
    quoted = diff.replace("+++ b/a.rs", '+++ "b/\\303\\274.rs"')
    row(check_diff(quoted, [], set()) == ["ü.rs:6: private-address literal (192.168/16)"],
        "diff: a C-quoted path is unquoted and checked")
    odd = diff.replace("+++ b/a.rs", '+++ "b/a\\x.rs\\"')
    row(len(check_diff(odd, [], set())) == 1, "diff: a malformed quoted path is read, no crash")
    named = diff.replace("+++ b/a.rs", f"+++ b/{H}.rs").replace(f"+x {H}\n", "")
    refs = check_diff(named, [], set())
    row(len(refs) == 1 and H not in refs[0], "diff: a literal in a new path: refused, redacted")

    # The CLI's stdin arms, run as the hooks run them. Not `-I`: it would
    # ignore PYTHONIOENCODING, which stands in for a Windows seat's cp1252.
    def cli(mode, data):
        with tempfile.TemporaryDirectory() as cwd:
            return subprocess.run(
                [sys.executable, __file__, mode] + (["-"] if mode == "--message" else []),
                input=data.encode(), cwd=cwd, capture_output=True,
                env={**os.environ, "PYTHONIOENCODING": "cp1252",
                     "PROXENOS_ADDRESS_DENYLIST": os.devnull + ".absent"})
    r = cli("--diff", "diff --git a/g b/g\n--- a/g\n+++ b/g\n@@ -0,0 +1 @@\n+\u03c0\u03c1\u03cc\u03be\u03b5\u03bd\u03bf\u03c2\n")
    row(r.returncode == 0 and b"Traceback" not in r.stderr, "--diff reads UTF-8 stdin under cp1252")
    r = subprocess.run([sys.executable, "-I", __file__, "--diff", "--tip", "HEAD"], input=b"",
                       capture_output=True)
    row(r.returncode == 1 and b"usage:" in r.stderr, "--diff --tip REV: refused as usage (nothing reads a tip)")
    r = cli("--message", "fix: x\n\n# ------------------------ >8 ------------------------\n" + H + "\n")
    row(r.returncode == 1, "--message - (a stored message): a literal below a scissors line refused")

    # The temp repos below read no global or system git config (a user's diff
    # or commit settings would reshape what the rows see); the environment is
    # restored when the block ends, on every exit. No other GIT_* variable is
    # left: a hook's GIT_DIR, GIT_WORK_TREE or GIT_INDEX_FILE would aim the temp
    # repos' git at the real repository.
    from unittest import mock
    with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull,
                                                                GIT_CONFIG_NOSYSTEM="1"):
        for k in [k for k in os.environ if k.startswith("GIT_")
                  and k not in ("GIT_CONFIG_GLOBAL", "GIT_CONFIG_NOSYSTEM")]:
            del os.environ[k]
        # The denylist loader.
        p = Path(tmp) / "deny"
        p.write_text(f"# infra\n{q(203, 0, 113, 50)}\n2001:db8::/32  # v6\nnonsense\n")
        old = os.environ.get("PROXENOS_ADDRESS_DENYLIST")
        os.environ["PROXENOS_ADDRESS_DENYLIST"] = str(p)
        try:
            nets, refs = load_denylist()
            row(len(nets) == 2 and len(refs) == 1, "denylist: two entries, one bad line refused")
            os.environ["PROXENOS_ADDRESS_DENYLIST"] = str(Path(tmp) / "absent")
            row(load_denylist() == ([], []), "denylist absent: nothing loaded, nothing refused")
            p.write_bytes(f"{q(203, 0, 113, 50)}\n".encode("utf-16"))
            os.environ["PROXENOS_ADDRESS_DENYLIST"] = str(p)
            nets, refs = load_denylist()
            row(not nets and len(refs) == 1 and "not UTF-8" in refs[0],
                "denylist not UTF-8: refused as unreadable, no traceback")
        finally:
            if old is None:
                del os.environ["PROXENOS_ADDRESS_DENYLIST"]
            else:
                os.environ["PROXENOS_ADDRESS_DENYLIST"] = old

        # --local-tree: the scrub's instrument. A planted infrastructure
        # address is refused by entry number, its near misses pass, and a
        # machine without a usable list reads no pass.
        infra = q(203, 0, 113, 50)
        local = [ipaddress.ip_network(q(198, 51, 100, 0) + "/24"), ipaddress.ip_network(infra)]
        refs = flat(denylisted_hits({"docs/run.log": f"ok\nrelay {infra}:443\n"}, {}, local))
        row(refs == ["docs/run.log:2: denylisted address (entry 2)"] and infra not in refs[0],
            "--local-tree: a planted address refused by entry number, not literal")
        row(not flat(denylisted_hits({"docs/run.log": f"{q(203, 0, 113, 51)} {q(192, 0, 2, 9)}\n"}, {}, local)),
            "--local-tree: a documentation-range near miss passes")
        refs = flat(denylisted_hits({f"logs/{infra}.txt": "clean\n"}, {}, local))
        row(len(refs) == 1 and ":0:" in refs[0] and infra not in refs[0],
            "--local-tree: an address in a path refused, the path redacted")
        row(bool(flat(denylisted_hits({"third_party/x/a.txt": f"{infra} {MARKER}\n"}, {}, local))),
            "--local-tree: no exempt prefix, no marker")
        v6 = [ipaddress.ip_network("2001:db" + "8:1::/48")]
        row(flat(denylisted_hits({"docs/v6.log": "relay [2001:db" + "8:1::5]:443\n"}, {}, v6))
            == ["docs/v6.log:1: denylisted address (entry 1)"],
            "--local-tree: an address in an IPv6 entry refused")
        row(not flat(denylisted_hits({"docs/v6.log": "relay 2001:db" + "8:2::5\n"}, {}, v6)),
            "--local-tree: an address outside the IPv6 entry passes")

        def local_tree(text):
            env = {**os.environ, "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "absent")}
            if text is not None:
                (Path(tmp) / "local").write_text(text)
                env["PROXENOS_ADDRESS_DENYLIST"] = str(Path(tmp) / "local")
            return subprocess.run([sys.executable, "-I", __file__, "--local-tree"], env=env,
                                  capture_output=True, text=True)
        for name, text in [("absent", None), ("empty", "# none yet\n\n"),
                           ("with a bad line", f"{infra}\nnonsense\n")]:
            r = local_tree(text)
            row(r.returncode == 2 and not r.stdout and "nothing was checked" in r.stderr,
                f"--local-tree: a list {name} refuses, nothing checked")

        # Tree mode reads `git ls-files`: an untracked file is not scanned, a
        # binary is skipped, a UTF-16 file is read, a symlink is not followed.
        repo = Path(tmp) / "repo"
        repo.mkdir()
        git = ["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t",
               "-c", "commit.gpgsign=false"]
        subprocess.run(git + ["init", "-q"], check=True)
        (repo / "a.txt").write_text(f"{H}\n")
        (repo / "bin.dat").write_bytes(b"\0" + H.encode())
        (repo / "u16.txt").write_bytes(f"x {H}\n".encode("utf-16"))
        (repo / "untracked.txt").write_text(f"{H}\n")
        (repo / "link.txt").symlink_to(repo / "untracked.txt")
        subprocess.run(git + ["add", "a.txt", "bin.dat", "u16.txt", "link.txt"], check=True)
        files = tracked_files(repo)
        row(sorted(files) == ["a.txt", "u16.txt"],
            "tree: tracked text only (no binary, symlink, untracked)")
        row(bool(scan("u16.txt", files.get("u16.txt", ""))), "tree: a UTF-16 file's literal is found")

        # --pin's base is per ENTRY: a scrub committed without a re-pin, then
        # an unrelated allow-list edit, still re-pins (the base is where F's
        # line was written, not the allow-list's latest commit).
        (repo / "scripts").mkdir()
        (repo / "f.txt").write_text(f"{H}\n{H}\n")
        tsv = "# list\n" + f"f.txt\t2\t{digest(literals('f.txt', f'{H}' + chr(10) + f'{H}' + chr(10)))}\tevidence\n"
        (repo / ALLOWLIST).write_text(tsv)
        subprocess.run(git + ["add", "f.txt", ALLOWLIST], check=True)
        subprocess.run(git + ["commit", "-qm", "list"], check=True)
        (repo / "f.txt").write_text(f"{H}\n")
        subprocess.run(git + ["commit", "-qam", "scrub one"], check=True)
        tsv = tsv.replace("# list", "# list, reworded")
        (repo / ALLOWLIST).write_text(tsv)
        subprocess.run(git + ["commit", "-qam", "reword"], check=True)
        now = {"f.txt": f"{H}\n"}
        text, refs = pin(now, tsv, pinned_files(repo, tsv))
        row(not refs and "f.txt\t1\t" in text,
            "--pin: a committed scrub re-pins after an unrelated allow-list edit")
        (repo / "f.txt").write_text(f"{H}\n{q(10, 9, 9, 9)}\n")
        subprocess.run(git + ["commit", "-qam", "swap committed"], check=True)
        refs = pin({"f.txt": f"{H}\n{q(10, 9, 9, 9)}\n"}, tsv, pinned_files(repo, tsv))[1]
        row(any("only shrinks" in r for r in refs), "--pin: a committed swap is refused against the entry's base")
        row(pinned_files(repo, tsv + "g.txt\t1\t" + "0" * 16 + "\tx\n").keys() == {"f.txt"},
            "--pin: an uncommitted entry has no base")

        # --local-tree end to end, run from a copy in this repo so its tree is
        # the one read.
        copy = repo / "scripts" / Path(__file__).name
        copy.write_text(Path(__file__).read_text(encoding="utf-8"), encoding="utf-8")
        # A binary is never read as text, but its path is: here and in CI's
        # tree mode.
        (repo / f"{infra}.bin").write_bytes(b"\0")
        (repo / f"{H}.bin").write_bytes(b"\0")
        # --local-tree also reads a binary's bytes for the denylist.
        (repo / "inner.dat").write_bytes(b"\0relay " + infra.encode() + b"\n")
        # ...and the raw bytes of a file whose first two bytes look like a
        # UTF-16 BOM, with a NUL after them or none.
        (repo / "bom-nul.dat").write_bytes(b"\xff\xfe\x01\0relay " + infra.encode() + b"\n")
        (repo / "bom-ascii.dat").write_bytes(b"\xff\xferelay " + infra.encode() + b"\n")
        subprocess.run(git + ["add", f"{infra}.bin", f"{H}.bin", "inner.dat", "bom-nul.dat",
                              "bom-ascii.dat"], check=True)
        subprocess.run(git + ["commit", "-qm", "binaries"], check=True)
        refs = check_files(tracked_paths(repo)[0], "")[1]
        row(any(":0: private-address literal" in r for r in refs) and not any(H in r for r in refs),
            "tree: a binary's path with a private literal refused, redacted")
        for name, entry, code, out in [("no hit: passes", q(198, 51, 100, 0) + "/24", 0, "ok: "),
                                       ("a hit: refused", H, 1, "a.txt:1: denylisted address (entry 1)"),
                                       ("a binary's path: refused", infra, 1,
                                        "<a path carrying a denylisted address>:0: denylisted"),
                                       ("a binary's bytes: refused", infra, 1,
                                        "inner.dat:1: denylisted address (entry 1)"),
                                       ("BOM-looking bytes then a NUL: refused", infra, 1,
                                        "bom-nul.dat:1: denylisted address (entry 1)"),
                                       ("BOM-looking bytes then ASCII: refused", infra, 1,
                                        "bom-ascii.dat:1: denylisted address (entry 1)")]:
            (Path(tmp) / "run-list").write_text(entry + "\n")
            r = subprocess.run([sys.executable, "-I", str(copy), "--local-tree"], capture_output=True,
                               text=True, env={**os.environ,
                                               "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
            row(r.returncode == code and out in r.stdout and H not in r.stdout + r.stderr
                and infra not in r.stdout + r.stderr
                and MARKER not in r.stderr, f"--local-tree on a tree, {name}")

        # --diff reads a binary section by its ids, from the
        # script's own repository; nothing is read from disk (the files are
        # not there), and an id it cannot read is refused as unchecked.
        def put_blob(data):
            return subprocess.run(git + ["hash-object", "-w", "--stdin"], input=data,
                                  capture_output=True).stdout.decode().strip()
        ids = {"w16.txt": put_blob(f"relay {infra}\n".encode("utf-16")),
               "c16.txt": put_blob("clean\n".encode("utf-16")), "gone.bin": "f" * 40}
        for name, f, code in [("a hit in the blob refused", "w16.txt", 1),
                              ("a clean blob passes", "c16.txt", 0),
                              ("an id not in the store refused", "gone.bin", 1)]:
            sec = (f"diff --git a/{f} b/{f}\nnew file mode 100644\nindex {'0' * 40}..{ids[f]}\n"
                   f"Binary files /dev/null and b/{f} differ\n")
            r = subprocess.run([sys.executable, "-I", str(copy), "--diff"], input=sec, capture_output=True,
                               text=True, env={**os.environ,
                                               "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
            row(r.returncode == code and infra not in r.stdout + r.stderr
                and (code == 0 or ("denylisted" in r.stdout if f == "w16.txt" else "not checked" in r.stdout)),
                f"--diff, by id: {name}")

        # --diff as the pre-push hook runs it: its diff flags are read from
        # .githooks/pre-push itself, so these rows cannot drift from the hook.
        # An edit to a committed UTF-16 file that holds a denylisted address
        # passes when it adds none, and is refused when it adds one.
        hook_text = (Path(__file__).resolve().parent.parent / ".githooks" / "pre-push").read_text()
        feed = re.findall(r'git diff (-U0 [^"\'$\\|\n]*?) "\$base" "\$tip" \| python3 -I "\$lint" --diff',
                          re.sub(r"\\\n\s*", " ", hook_text))
        row(len(feed) == 1, "--diff as the hook runs it: the hook's one lint-feed diff line found")
        hook_flags = feed[0].split() if len(feed) == 1 else []

        def hook_diff(a, b):
            return subprocess.run(git + ["diff", *hook_flags, a, b], capture_output=True).stdout
        (Path(tmp) / "run-list").write_text(infra + "\n")
        held16 = repo / "held16.txt"
        held16.write_bytes(f"relay {infra}\n".encode("utf-16"))
        subprocess.run(git + ["add", "held16.txt"], check=True)
        subprocess.run(git + ["commit", "-qm", "held"], check=True)
        for name, more, code in [("adds none: passes", "more\n", 0),
                                 ("adds one: refused", f"relay {infra}\n", 1)]:
            base = subprocess.run(git + ["rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
            held16.write_bytes((held16.read_bytes().decode("utf-16") + more).encode("utf-16"))
            subprocess.run(git + ["commit", "-qam", name], check=True)
            d = hook_diff(base, "HEAD")
            r = subprocess.run([sys.executable, "-I", str(copy), "--diff"], input=d,
                               capture_output=True, cwd=repo, env={**os.environ,
                               "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
            row(r.returncode == code and b"Binary files" in d and infra.encode() not in r.stdout + r.stderr,
                f"--diff as the hook runs it, an edited UTF-16 file that {name}")
        # A path ending in a CR beside a clean sibling: its own blob is read
        # by id, never the sibling's.
        base = subprocess.run(git + ["rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        (repo / "k.bin").write_bytes(b"\0clean\n")
        (repo / "k.bin\r").write_bytes(b"\0relay " + infra.encode() + b"\n")
        subprocess.run(git + ["add", "k.bin", "k.bin\r"], check=True)
        subprocess.run(git + ["commit", "-qm", "cr sibling"], check=True)
        cr = (base, subprocess.run(git + ["rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip())
        d = hook_diff(*cr)
        r = subprocess.run([sys.executable, "-I", str(copy), "--diff"], input=d,
                           capture_output=True, cwd=repo, env={**os.environ,
                           "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
        row(r.returncode == 1 and b"denylisted" in r.stdout and infra.encode() not in r.stdout + r.stderr,
            "--diff as the hook runs it, a binary whose path ends in a CR beside a clean sibling: read by id, refused")
        # A path that is not valid UTF-8 beside its replacement-character
        # sibling: its own blob is read by id, never the sibling's.
        base = subprocess.run(git + ["rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        (repo / "k\ufffd.bin").write_bytes(b"\0clean\n")
        bad = subprocess.run(git + ["hash-object", "-w", "--stdin"], input=b"\0relay " + infra.encode() + b"\n",
                             capture_output=True).stdout.decode().strip()
        subprocess.run(git + ["add", "k\ufffd.bin"], check=True)
        subprocess.run([*git, "update-index", "--add", "--cacheinfo", b"100644,%s,k\xe9.bin" % bad.encode()],
                       check=True)
        subprocess.run(git + ["commit", "-qm", "invalid utf-8 sibling"], check=True)
        subprocess.run(git + ["rm", "-q", "--cached", b"k\xe9.bin"], check=True)  # not on disk: keep the tree HEAD
        subprocess.run(git + ["commit", "-qm", "drop it again"], check=True)
        d = hook_diff(base, "HEAD~1")
        r = subprocess.run([sys.executable, "-I", str(copy), "--diff"], input=d,
                           capture_output=True, cwd=repo, env={**os.environ,
                           "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
        row(r.returncode == 1 and b"denylisted" in r.stdout and infra.encode() not in r.stdout + r.stderr,
            "--diff as the hook runs it, a binary path that is not valid UTF-8 beside its sibling: read by id, refused")
        # A user's diff config in the repo cannot reshape that input: the
        # pinned flags keep the `b/` headers (diff.noprefix) and a real diff
        # (an external diff that fails).
        subprocess.run(git + ["config", "diff.noprefix", "true"], check=True)
        subprocess.run(git + ["config", "diff.external", "false"], check=True)
        r = subprocess.run([sys.executable, "-I", str(copy), "--diff"], input=hook_diff(*cr),
                           capture_output=True, cwd=repo, env={**os.environ,
                           "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
        subprocess.run(git + ["config", "--unset", "diff.noprefix"], check=True)
        subprocess.run(git + ["config", "--unset", "diff.external"], check=True)
        row(r.returncode == 1 and b"denylisted" in r.stdout and infra.encode() not in r.stdout + r.stderr,
            "--diff as the hook runs it, under the repo's diff.noprefix and a failing diff.external: refused")

        # The tree on disk must be HEAD: an uncommitted edit, and a tracked
        # file with nothing on disk, each refuse with nothing checked.
        def dirty_run(name):
            r = subprocess.run([sys.executable, "-I", str(copy), "--local-tree"], capture_output=True,
                               text=True, env={**os.environ,
                                               "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "run-list")})
            row(r.returncode == 2 and not r.stdout and "nothing was checked" in r.stderr,
                f"--local-tree: {name} refuses, nothing checked")
        # The tree is settled before any file is read: a dirty tree with an
        # unreadable tracked file refuses (exit 2), no traceback.
        (repo / "inner.dat").chmod(0)
        (repo / "a.txt").write_text("edited\n")
        dirty_run("an uncommitted edit beside an unreadable file")
        (repo / "inner.dat").chmod(0o644)
        dirty_run("an uncommitted edit")
        # The tracked paths are listed once.
        real_run, calls = subprocess.run, []
        subprocess.run = lambda cmd, *a, **k: calls.append(cmd) or real_run(cmd, *a, **k)
        try:
            tracked_paths(repo, binary_bytes=True)
        finally:
            subprocess.run = real_run
        row(sum("ls-files" in c for c in calls) == 1, "tree: the tracked paths are listed once")
        subprocess.run(git + ["checkout", "-q", "--", "a.txt"], check=True)
        subprocess.run(git + ["update-index", "--assume-unchanged", "a.txt"], check=True)
        (repo / "a.txt").write_text("edited\n")
        dirty_run("an edit to an assume-unchanged file")
        subprocess.run(git + ["update-index", "--no-assume-unchanged", "a.txt"], check=True)
        subprocess.run(git + ["checkout", "-q", "--", "a.txt"], check=True)
        subprocess.run(git + ["update-index", "--skip-worktree", "a.txt"], check=True)
        (repo / "a.txt").unlink()
        dirty_run("a tracked file with nothing on disk")

        # --pin builds from the paths the tree mode counts: a binary whose
        # PATH holds a grandfathered literal, and a symlink whose target
        # does, keep their hand-made entries. (The binary's entry line names
        # the literal, so it carries the marker in its reason.)
        pr = Path(tmp) / "pinrepo"
        (pr / "scripts").mkdir(parents=True)
        pgit = ["git", "-C", str(pr), "-c", "user.name=t", "-c", "user.email=t@t",
                "-c", "commit.gpgsign=false"]
        subprocess.run(pgit + ["init", "-q"], check=True)
        (pr / f"{H}.bin").write_bytes(b"\0")
        (pr / "lnk").symlink_to(f"logs/{H}.log")
        listed = ("# list\n" + f"{H}.bin\t1\t{digest(literals(f'{H}.bin', ''))}\tbinary, {MARKER}\n"
                  + f"lnk\t1\t{digest(literals('lnk', f'logs/{H}.log'))}\tsymlink\n")
        (pr / ALLOWLIST).write_text(listed)
        subprocess.run(pgit + ["add", f"{H}.bin", "lnk", ALLOWLIST], check=True)
        subprocess.run(pgit + ["commit", "-qm", "listed"], check=True)
        pcopy = pr / "scripts" / Path(__file__).name
        pcopy.write_text(Path(__file__).read_text(encoding="utf-8"), encoding="utf-8")
        r = subprocess.run([sys.executable, "-I", str(pcopy), "--pin"], capture_output=True, text=True)
        row(r.returncode == 0 and r.stdout == listed and H not in r.stderr,
            "--pin keeps the entries of a binary's path and a symlink's target")
        tree = subprocess.run([sys.executable, "-I", str(pcopy)], capture_output=True, text=True)
        row(tree.returncode == 0, "tree mode passes the same two entries (the fixture is CI-green)")

        # The exception file end to end: the tree mode reads its B rows,
        # --local-tree its A rows, each at an exact count.
        xr = Path(tmp) / "excrepo"
        (xr / "scripts").mkdir(parents=True)
        xgit = ["git", "-C", str(xr), "-c", "user.name=t", "-c", "user.email=t@t",
                "-c", "commit.gpgsign=false"]
        subprocess.run(xgit + ["init", "-q"], check=True)
        xinfra = q(203, 0, 113, 7)
        rec = f"ssh host.{PRIVATE_DOMAIN}\nrelay {xinfra}\n"
        (xr / "rec.txt").write_text(rec)
        (xr / EXCEPTIONS).write_text("# x\n" + "".join(
            f"{c}\trec.txt\t1\t{hashlib.sha256(rec.encode()).hexdigest()}\tpinned\n" for c in "BA"))
        xcopy = xr / "scripts" / Path(__file__).name
        xcopy.write_text(Path(__file__).read_text(encoding="utf-8"), encoding="utf-8")
        (Path(tmp) / "x-list").write_text(xinfra + "\n")
        xenv = {**os.environ, "PROXENOS_ADDRESS_DENYLIST": str(Path(tmp) / "x-list")}

        def xrun(*a):
            subprocess.run(xgit + ["add", "-A"], check=True)
            subprocess.run(xgit + ["commit", "-qm", "x", "--allow-empty"], check=True)
            return subprocess.run([sys.executable, "-I", str(xcopy), *a], capture_output=True,
                                  text=True, env=xenv)

        def clean(r):
            out = (r.stdout + r.stderr).lower()
            return PRIVATE_DOMAIN not in out and xinfra not in out

        r = xrun()
        row(r.returncode == 0 and "1 excepted line(s) in 1 listed file(s)" in r.stdout and clean(r),
            "tree: a B-listed file at its count passes")
        r = xrun("--local-tree")
        row(r.returncode == 0 and "1 excepted in 1 listed file(s)" in r.stdout and clean(r),
            "--local-tree: an A-listed file at its count passes")
        (xr / "rec.txt").write_text(f"relay {xinfra}\nssh host.{PRIVATE_DOMAIN}\n")
        r = xrun()
        row(r.returncode == 1 and "class B: the file is not the bytes" in r.stdout and clean(r),
            "tree: a B-listed file's same-count swap refused (its sha256)")
        r = xrun("--local-tree")
        row(r.returncode == 1 and "class A: the file is not the bytes" in r.stdout and clean(r),
            "--local-tree: an A-listed file's same-count swap refused (its sha256)")
        (xr / "rec.txt").write_text(rec)
        (xr / "blob.bin").write_bytes(b"\0\0ssh host." + PRIVATE_DOMAIN.encode() + b"\n")
        r = xrun()
        row(r.returncode == 1 and "blob.bin:1: the private domain" in r.stdout and clean(r),
            "tree: the domain in a binary's bytes refused, redacted")
        (xr / "blob.bin").unlink()
        (xr / "rec.txt").write_text(f"ssh host.{PRIVATE_DOMAIN}\nssh b.{PRIVATE_DOMAIN}\n"
                                    f"relay {xinfra}\nrelay {xinfra}\n")
        r = xrun()
        row(r.returncode == 1 and "(class B listed for 1, found 2)" in r.stdout and clean(r),
            "tree: a B-listed file above its count refused, redacted")
        r = xrun("--local-tree")
        row(r.returncode == 1 and "(class A listed for 1, found 2)" in r.stdout and clean(r),
            "--local-tree: an A-listed file above its count refused, redacted")
        (xr / "rec.txt").write_text("clean\n")
        r = xrun()
        row(r.returncode == 1 and "class B listed for 1, found 0" in r.stdout,
            "tree: a B-listed file below its count refused (lower the entry)")
        r = xrun("--local-tree")
        row(r.returncode == 1 and "class A listed for 1, found 0" in r.stdout,
            "--local-tree: an A-listed file below its count refused (lower the entry)")

    # The exception file's parser and its application, as pure functions.
    Z = "0" * 64
    good = f"# head\nB\tr.txt\t2\t{Z}\tpinned\nA\tr.txt\t1\t{Z}\tpinned\n"
    row(parse_exceptions(good) == ({("B", "r.txt"): (2, Z), ("A", "r.txt"): (1, Z)}, []),
        "exceptions: a B and an A row for one file parse")
    for name, bad, want in [("class C", f"C\tr.txt\t1\t{Z}\tx\n", "class A or B"),
                            ("a zero count", f"B\tr.txt\t0\t{Z}\tx\n", "zero count"),
                            ("a glob", f"B\tdocs/*\t1\t{Z}\tx\n", "never globs"),
                            ("a directory", f"B\tdocs/\t1\t{Z}\tx\n", "never globs"),
                            ("a blank reason", f"B\tr.txt\t1\t{Z}\t \n", "<TAB>reason"),
                            ("a non-ASCII digit", f"B\tr.txt\t\u00b2\t{Z}\tx\n", "<TAB>reason"),
                            ("four fields (no sha256)", "B\tr.txt\t1\tx\n", "<TAB>reason"),
                            ("a short sha256", "B\tr.txt\t1\tabc123\tx\n", "<TAB>reason"),
                            ("an upper-case sha256", f"B\tr.txt\t1\t{'A' * 64}\tx\n", "<TAB>reason"),
                            ("a tab in a path", f"B\tr\t.txt\t1\t{Z}\tx\n", "<TAB>reason"),
                            ("a duplicate", f"B\tr.txt\t1\t{Z}\tx\nB\tr.txt\t1\t{Z}\tx\n", "listed twice")]:
        row(any(want in r for r in parse_exceptions(bad)[1]), f"exceptions: {name} refused")
    seat = f"ssh host.{PRIVATE_DOMAIN}\n"
    dfiles = {"r.txt": seat * 2, "s.txt": seat, "t.txt": "clean\n"}
    dh = domain_hits(dfiles)
    row(sorted(dh) == ["r.txt", "s.txt"] and len(dh["r.txt"]) == 2
        and not any(PRIVATE_DOMAIN in h for hs in dh.values() for h in hs),
        "domain hits: one per line, named path:line, no value")
    row(list(domain_hits({f"logs/host.{PRIVATE_DOMAIN}.txt": ""}).values())
        == [["<a path carrying the private domain>:0: the private domain"]],
        "domain hits: a path carrying the domain, redacted")
    row(len(domain_hits({"r.txt": f"a.{PRIVATE_DOMAIN} b.{PRIVATE_DOMAIN}\n"})["r.txt"]) == 1,
        "domain hits: two on one line count once (class B counts lines)")
    row(list(domain_hits({"b.bin": ""}, {"b.bin": f"\0ssh host.{PRIVATE_DOMAIN}\n"}).values())
        == [["b.bin:1: the private domain"]], "domain hits: a binary's raw bytes are read")
    row(len(domain_hits({"m.txt": seat}, {"m.txt": seat})["m.txt"]) == 1,
        "domain hits: a line both readings hold counts once")
    dp = f"logs/host.{PRIVATE_DOMAIN}.txt"
    row(apply_exceptions("B", domain_hits({dp: ""}), {dp: ""}, f"B\t{dp}\t1\t{Z}\tx\n", shown) == [],
        "exceptions: a B-listed file whose path holds the domain passes at its count (line 0)")
    xr2 = apply_exceptions("B", dh, dfiles, f"B\tr.txt\t2\t{Z}\tx\n", shown)
    row(xr2 == ["s.txt:1: the private domain"], "exceptions: a listed file at its count passes, "
        "an unlisted one is refused")
    row(any("(class B listed for 1, found 2)" in r
            for r in apply_exceptions("B", dh, dfiles, f"B\tr.txt\t1\t{Z}\tx\nB\ts.txt\t1\t{Z}\tx\n",
                                      shown)),
        "exceptions: above the listed count, every hit refused with both counts")
    row(any("class B listed for 3, found 2; lower or remove" in r
            for r in apply_exceptions("B", dh, dfiles, f"B\tr.txt\t3\t{Z}\tx\nB\ts.txt\t1\t{Z}\tx\n",
                                      shown)),
        "exceptions: below the listed count, the entry refused")
    row(any("class B listed for 1, found 0" in r
            for r in apply_exceptions("B", dh, dfiles, f"B\tr.txt\t2\t{Z}\tx\nB\ts.txt\t1\t{Z}\tx\n"
                                      f"B\tt.txt\t1\t{Z}\tx\n", shown)),
        "exceptions: a listed clean file refused (remove the entry)")
    row(any("not a tracked file" in r
            for r in apply_exceptions("B", {}, dfiles, f"B\tgone.txt\t1\t{Z}\tx\n", shown)),
        "exceptions: a row for an untracked path refused")
    row(len(apply_exceptions("B", dh, dfiles, f"A\tr.txt\t2\t{Z}\tx\nA\ts.txt\t1\t{Z}\tx\n",
                             shown)) == 3,
        "exceptions: an A row excuses no B hit")
    one = "1" * 64
    exc = f"B\tr.txt\t2\t{one}\tx\nB\ts.txt\t1\t{Z}\tx\n"
    row(apply_exceptions("B", dh, dfiles, exc, shown, {"r.txt": one, "s.txt": Z}.get) == [],
        "exceptions: listed files at their counts and sha256 pass")
    row(any(r.endswith("reviewed edit of its row") and "r.txt: class B: the file is not the bytes" in r
            for r in apply_exceptions("B", dh, dfiles, exc, shown, {"r.txt": Z, "s.txt": Z}.get)),
        "exceptions: a listed file whose bytes are not its sha256 refused (a same-count swap)")
    row(pin_exceptions("# h\nB\tr.txt\t2\tx\n", lambda path: Z) == (f"# h\nB\tr.txt\t2\t{Z}\tx\n", []),
        "--pin-exceptions: a row's missing sha256 written")
    row(pin_exceptions(f"B\tr.txt\t2\t{Z}\tx\n", lambda path: Z) == (f"B\tr.txt\t2\t{Z}\tx\n", []),
        "--pin-exceptions: a matching sha256 kept")
    row(any("never moves a pin" in r for r in pin_exceptions(f"B\tr.txt\t2\t{Z}\tx\n", lambda path: one)[1]),
        "--pin-exceptions: a sha256 the file no longer matches refused, never moved")

    def gone(path):
        raise FileNotFoundError(path)
    row(any("no such file to pin" in r for r in pin_exceptions("B\tgone.txt\t1\tx\n", gone)[1]),
        "--pin-exceptions: a row for a missing file refused")
    row(any("its reason is missing" in r for r in pin_exceptions(f"B\tr.txt\t2\t{one}\n", lambda path: Z)[1]),
        "--pin-exceptions: a four-field row whose fourth field is a sha256 refused (the pin never moves)")
    # A symlink is published as its target's text: file_sha hashes that text, the
    # tree mode reads it for the domain, and an exception row pins it.
    with tempfile.TemporaryDirectory() as sl:
        sroot, target = Path(sl), f"host.{PRIVATE_DOMAIN}/x"
        (sroot / "l").symlink_to(target)
        row(file_sha(sroot, "l") == hashlib.sha256(target.encode()).hexdigest(),
            "file_sha: a symlink's sha256 is its target's text, not followed")
        sfiles = tracked_paths(sroot, True, ["l"])[0]
        row(list(domain_hits(sfiles).values()) == [["l:1: the private domain"]],
            "tree: the domain in a symlink's target refused")
        pinned = f"B\tl\t1\t{file_sha(sroot, 'l')}\tx\n"
        passed = apply_exceptions("B", domain_hits(sfiles), sfiles, pinned, shown,
                                  lambda path: file_sha(sroot, path)) == []
        (sroot / "l").unlink()
        (sroot / "l").symlink_to(f"other.{PRIVATE_DOMAIN}/y")
        sfiles = tracked_paths(sroot, True, ["l"])[0]
        row(passed and any("the file is not the bytes" in r for r in apply_exceptions(
                "B", domain_hits(sfiles), sfiles, pinned, shown, lambda path: file_sha(sroot, path))),
            "exceptions: a B-listed symlink passes at its target's sha256; re-pointed at its count, refused")
    unet = [ipaddress.ip_network(q(203, 0, 113, 0) + "/24")]
    uinfra = q(203, 0, 113, 9)
    uh = denylisted_hits({"r.txt": f"relay {uinfra}\n", "b.dat": ""},
                         {"b.dat": f"\0relay {uinfra}\n"}, unet)
    row(sorted(uh) == ["b.dat", "r.txt"] and all(len(h) == 1 for h in uh.values())
        and not any(uinfra in h for hs in uh.values() for h in hs),
        "denylisted hits: text and raw bytes, one per address, no value")
    pair = f"relay {uinfra} via {uinfra}\n"
    row(len(denylisted_hits({"d.txt": pair}, {}, unet).get("d.txt", [])) == 2,
        "denylisted hits: two of one entry on one line count twice")
    mh = denylisted_hits({"e.txt": f"relay {uinfra}\n", "f.txt": f"relay {uinfra}\n"},
                         {"e.txt": f"relay {uinfra}\n", "f.txt": f"relay {uinfra}\n\0relay {uinfra}\n"}, unet)
    row(len(mh.get("e.txt", [])) == 1 and len(mh.get("f.txt", [])) == 2,
        "denylisted hits: text and raw meet as a multiset (no double count, a raw-only copy kept)")
    row(apply_exceptions("A", uh, {"r.txt": "", "b.dat": ""},
                         f"A\tr.txt\t1\t{Z}\tx\nA\tb.dat\t1\t{Z}\tx\n",
                         lambda path: shown(path, unet)) == [],
        "exceptions: A rows at their counts pass")
    for name, body in [("a 0x85 byte inside a UTF-8 character", f"\u2705 relay {uinfra}\n"),
                       ("a U+2028 inside the line", f"pre\u2028relay {uinfra}\n")]:
        data = body.encode() + b"\0"
        row(len(denylisted_hits({"z.txt": data.decode()}, {"z.txt": data.decode("latin-1")},
                                unet).get("z.txt", [])) == 1,
            f"denylisted hits: text and raw meet when their line numbers drift ({name})")
    row(private_hits("\uff11" + H) == ["192.168/16"],
        "a fullwidth digit glued before a quad: the quad is still read (ASCII digits only)")
    tup = uinfra.split(".")
    spaced = (f"relay [{tup[0]},\u2003{tup[1]},{tup[2]},{tup[3]}]\n".encode()
            + f"relay [{tup[0]},".encode() + b"\xa0" + f"{tup[1]},{tup[2]},{tup[3]}]\n".encode() + b"\0")
    text_lines = spaced.decode("utf-8", "replace").split("\n")[:2]
    raw_lines = spaced.decode("latin-1").split("\n")[:2]
    row(all(line_hits(a, unet, private=False) == line_hits(b, unet, private=False)
            for a, b in zip(text_lines, raw_lines)),
        "an em space or a no-break byte in a tuple: the text and raw readings agree (ASCII classes only)")
    row(not [r for r in check_diff(binsec("p.bin"), unet, set(), blobs(spaced)) if "denylisted" in r],
        "binary arm: neither spacing is read, so one reading cannot cover the other's copy")

    print(f"{'FAILED' if failures else 'ok'}: {failures} failing row(s) of {rows}")
    return failures == 0


def main():
    args = sys.argv[1:]
    if args == ["--test"]:
        sys.exit(0 if self_test() else 1)
    allow_path = ROOT / ALLOWLIST
    allow_text = allow_path.read_text(encoding="utf-8") if allow_path.exists() else ""
    exc_path = ROOT / EXCEPTIONS
    exc_text = exc_path.read_text(encoding="utf-8") if exc_path.exists() else ""
    if args == ["--pin"]:
        files = tracked_paths(ROOT)[0]  # what the tree mode counts
        text, refusals = pin(files, allow_text, pinned_files(ROOT, allow_text))
        if not refusals:
            sys.stdout.write(text)
            return
        print("\n".join(refusals), file=sys.stderr)
        sys.exit("FAILED: --pin refused; nothing written")
    if args == ["--pin-exceptions"]:
        text, refusals = pin_exceptions(exc_text, lambda path: file_sha(ROOT, path))
        if not refusals:
            sys.stdout.write(text)
            return
        print("\n".join(refusals), file=sys.stderr)
        sys.exit("FAILED: --pin-exceptions refused; nothing written")
    if args and args[0] in ("--message", "--diff") and not denylist_path().exists():
        # Every run says so: without the list, nothing here stops a public
        # infrastructure address.
        print(f"note: no address denylist at {denylist_path()}; public infrastructure "
              f"addresses are NOT checked", file=sys.stderr)
    if len(args) == 2 and args[0] == "--message":
        denylist, refusals = load_denylist()
        if args[1] == "-":  # stored messages (pre-push)
            refusals += check_message(stdin_text(), denylist)
        else:
            refusals += check_message(
                Path(args[1]).read_text(encoding="utf-8", errors="replace"), denylist)
    elif args == ["--diff"]:
        denylist, refusals = load_denylist()
        # The blobs are read by the ids the diff names, in the script's own
        # repository. A worktree diff's new id may be in no object store: that
        # section is refused as unchecked.
        def read_blobs(reqs):
            """Old and new blobs by id: one --batch."""
            ids = sorted({i for pair in reqs for i in pair if i})
            got = dict(zip(ids, cat_batch(ROOT, ids)))
            return [(got.get(o) if o else None, got.get(n)) for o, n in reqs]
        refusals += check_diff(stdin_text(), denylist, set(parse_allowlist(allow_text)[0]),
                               read_blobs)
    elif args == ["--local-tree"]:
        denylist, refusals = load_denylist()
        if not denylist_path().exists():
            refusals.append(f"no address denylist at {denylist_path()}")
        elif not refusals and not denylist:
            refusals.append(f"{denylist_path()}: no entries")
        if refusals:
            print("\n".join(refusals), file=sys.stderr)
            print("REFUSED: nothing was checked", file=sys.stderr)
            sys.exit(2)
        # A pass speaks for HEAD only when the tracked tree on disk is HEAD:
        # settled from one listing before any file is read.
        listing = tracked_list(ROOT)
        missing = [r for _, r in listing if not (ROOT / r).is_symlink() and not (ROOT / r).exists()]
        # One line per changed entry (a rename too; an odd path is quoted).
        changed = len(subprocess.run(["git", "-C", str(ROOT), "status", "--porcelain",
                                      "--untracked-files=no"],
                                     check=True, capture_output=True).stdout.splitlines())
        # `git status` does not compare an assume-unchanged or skip-worktree
        # path with its file, so a changed one would read as HEAD.
        changed += sum(1 for t, _ in listing if t.islower() or t == "S")
        if changed or missing:
            print(f"the tracked tree is not HEAD: {changed} path(s) changed, {len(missing)} "
                  f"with no file on disk; commit or restore them", file=sys.stderr)
            print("REFUSED: nothing was checked", file=sys.stderr)
            sys.exit(2)
        files, _, raw = tracked_paths(ROOT, binary_bytes=True, rels=[r for _, r in listing])
        hits = denylisted_hits(files, raw, denylist)
        refusals = apply_exceptions("A", hits, files, exc_text,
                                    lambda path: shown(path, denylist),
                                    lambda path: file_sha(ROOT, path))
        if not refusals:
            kept = sum(len(h) for h in hits.values())
            print(f"ok: no denylisted address in {len(files)} tracked path(s) "
                  f"({len(denylist)} denylist entries; {kept} excepted in {len(hits)} "
                  f"listed file(s))")
            return
        print("\n".join(refusals))
        sys.exit(f"FAILED: {len(refusals)} denylisted address(es). Use a hostname or a "
                 f"documentation-range address (192.0.2/24); no marker excuses one here")
    elif not args:
        files, _, raw = tracked_paths(ROOT, binary_bytes=True)
        total, refusals = check_files(files, allow_text)
        hits = domain_hits(files, raw)
        refusals += apply_exceptions("B", hits, files, exc_text, shown,
                                     lambda path: file_sha(ROOT, path))
        if not refusals:
            print(f"ok: no new private-address literal; {total} grandfathered in "
                  f"{len(parse_allowlist(allow_text)[0])} allow-listed file(s); the private "
                  f"domain on {sum(len(h) for h in hits.values())} excepted line(s) in "
                  f"{len(hits)} listed file(s)")
            return
    else:
        sys.exit("usage: check-private-addresses.py "
                 "[--test | --pin | --pin-exceptions | --message FILE|- | --diff | --local-tree]")
    for r in refusals:
        print(r)
    if refusals:
        print(f"FAILED: {len(refusals)} refusal(s). Use a hostname, a documentation-range "
              f"address (192.0.2/24), or mark a classifying fixture `{MARKER}`; name a seat "
              f"by its bare name, never under the private domain; "
              f"see the header of scripts/check-private-addresses.py")
        sys.exit(1)


if __name__ == "__main__":
    main()
