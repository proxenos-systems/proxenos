#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# python3 >= 3.9, standard library only; run as `python3 -I scripts/check-change-text.py ...`.
"""Change-text check: commit messages, PR bodies, review replies.

Three parts, on each --text:
  1. The word check: the word pattern and the absence pattern below, run with
     LC_ALL=C /usr/bin/grep. A prompt to re-read, not a detector.
  2. The quote check: each backticked or double-quoted string, hash, path,
     path:line, owed-item or future reference, ruling id and git ref in the text
     exists where the text says it does, at the stated head (with --diff: the head
     with the staged patch applied). FOUND means the string exists there; it does
     not mean the sentence around it is true. Two exceptions, both for an owed-item
     or future id only: with --ids-repo and --ids-head (a commit or a tree), the id
     is looked up in that tree instead (checks.py passes its trial merge with the
     base, the staged patch applied at a commit, so an id filed on the base after
     the branch forked is found); and an id whose
     file the patch deletes, or a commit in --range-base..head deletes, is FOUND as
     deleted (a text may name the item it removes or renumbers). A git ref (`origin/main`, `refs/...`,
     a range `A..B`) is checked as a ref, never as a path; a path the tree lacks
     that names a branch (`refs/heads/X` or `refs/remotes/origin/X`) is FOUND as
     that branch.
  3. A prompt, not a detector: artifact hashes (64 hex) and "N of N" / "N/N"
     counts, so the writer moves them to a record or cuts them.

Exit: 0 = every quoted item FOUND; 1 = one or more NOT FOUND or UNCHECKED;
2 = usage or input error. The word check and the prompt never set the exit code.

The script reads git without writing to it (no index, no object writes: a staged
patch is applied in memory), writes only --out, and never deletes anything.

Usage:
  check-change-text.py --repo DIR --head REV --text FILE [--text FILE]...
                       [--diff STAGED.patch] [--hash-dir DIR]... [--range-base REV]
                       [--ids-repo DIR --ids-head REV] --out FILE
  check-change-text.py --self-test --out DIR
"""
import argparse
import hashlib
import os
import re
import subprocess
import sys


def _load_gitpath(tool):
    """scripts/gitpath.py, loaded from beside this file (run under -I, which puts no script directory on the path):
    the one reading of a C-quoted git path. Missing, unreadable or broken: exit 2 naming it, never a run
    without it."""
    import importlib.util
    p = os.path.join(os.path.dirname(os.path.abspath(__file__)), "gitpath.py")
    try:
        spec = importlib.util.spec_from_file_location("gitpath", p)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod
    # Residual: os._exit or a KeyboardInterrupt in gitpath.py gets past this catch, and the scanner run alone then
    # exits with no output; through checks.py it is still a FAIL, since checks.py requires the scanner's output.
    except (Exception, SystemExit) as e:  # missing, unreadable, broken, or exiting: never a run without it
        sys.stderr.write("%s: ERROR: cannot load %s, which this script needs beside it: %s: %s\n"
                         % (tool, p, type(e).__name__, e))
        sys.exit(2)


gitpath = _load_gitpath("check-change-text")

GREP = "/usr/bin/grep"
# Words that often carry a claim the writer should re-read.
WORD_PATTERN = r"only|none|every|all|each|same|unchanged|never|always|nothing|because|since|earlier|identical|whole"
# Phrasings that state an absence, which a reader cannot see from the text.
ABSENCE_PATTERN = (r"not (recorded|captured|logged|printed|kept|run|read|checked|tested|shown)|"
                   r"(was|were|is|are|did|does|has|have) not|no [a-z-]+ (was|were|is|are|ran|runs)|"
                   r"absent|missing|without")
PATH_EXTS = ("md rs py sh ps1 psm1 toml yml yaml json jsonl log txt patch diff swift ts tsx js mjs cjs sql "
             "proto tsv csv lock raw zst roots xml plist out vhdx tar gz sha256 html css kt gradle bat cmd").split()
DISABLE = set()  # self-test controls only


def die(msg):
    sys.stderr.write("check-change-text: ERROR: " + msg + "\n")
    sys.exit(2)


def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()


def sha256_file(p):
    with open(p, "rb") as f:
        return sha256_bytes(f.read())


def now_label():
    return subprocess.run(["date"], capture_output=True, text=True, check=True).stdout.strip()


# ------------------------------------------------------------------ the tree

PATHSPEC_ENV = ("GIT_LITERAL_PATHSPECS", "GIT_GLOB_PATHSPECS", "GIT_NOGLOB_PATHSPECS", "GIT_ICASE_PATHSPECS")



def _diff_name(raw):
    """A `---`/`+++` line's path, its a/ or b/ prefix dropped: git ends a name that holds a space with a TAB, and
    C-quotes a name with a special or non-ASCII byte (octal escapes)."""
    raw = gitpath.c_unquote(raw.rstrip(b"\t"))
    return None if raw == b"/dev/null" else raw.split(b"/", 1)[1]

class Tree:
    """The stated head, optionally with a staged patch applied in memory."""

    def __init__(self, repo, head, patch_path=None, range_base=None, ids=None):
        self.repo = repo
        self.head = self._git("rev-parse", "--verify", head + "^{commit}").decode().strip()
        self.range_base = range_base  # an owed or future id whose file a commit in range_base..head deletes is FOUND
        self.ids = ids                # (repo, commit or tree): where owed and future ids are looked up, else the head
        self._ids_paths = None
        self._range_deleted = None
        self.patched = {}       # path -> bytes, or None when deleted
        self.unapplied = {}     # path -> reason
        self.added_lines = []   # (path, new_lineno, text)
        self.removed_lines = []  # (path, old_lineno, text): quotes of removed text are found here
        self.patch_binary = []
        if patch_path and "patch" not in DISABLE:
            with open(patch_path, "rb") as f:
                self._apply(f.read())
        self._paths = None

    def _git(self, *args, ok_fail=False, repo=None):
        # an inherited pathspec mode would undo `:(exclude,literal)` (GIT_LITERAL_PATHSPECS turns it into a name)
        env = {k: v for k, v in os.environ.items() if k not in PATHSPEC_ENV}
        r = subprocess.run(["git", "-C", repo or self.repo, "--no-pager"] + list(args), capture_output=True,
                           env=dict(env, LC_ALL="C"))
        if r.returncode != 0:
            if ok_fail:
                return None
            die("git %s: %s" % (" ".join(args), r.stderr.decode(errors="replace").strip()))
        return r.stdout

    def head_content(self, path):
        return self._git("cat-file", "blob", "%s:%s" % (self.head, path), ok_fail=True)

    def _apply(self, data):
        files = []
        cur = None
        for line in data.split(b"\n"):
            if line.startswith(b"diff --git "):
                cur = {"old": None, "new": None, "hunks": [], "binary": False, "new_file": False,
                       "deleted": False, "rename_from": None, "copy": False}
                files.append(cur)
                continue
            if cur is None:
                continue
            if cur["hunks"] and (line[:1] in (b" ", b"+", b"-", b"\\") or line == b""):
                if line == b"" and not cur["hunks"][-1]["lines"]:
                    continue
                cur["hunks"][-1]["lines"].append(line)
                continue
            if line.startswith(b"@@"):
                m = re.match(rb"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
                if not m:
                    die("bad hunk header: %r" % line)
                cur["hunks"].append({"old": int(m.group(1)), "new": int(m.group(3)), "lines": []})
            elif line.startswith(b"--- "):
                cur["old"] = _diff_name(line[4:])
            elif line.startswith(b"+++ "):
                cur["new"] = _diff_name(line[4:])
            elif line.startswith(b"new file mode"):
                cur["new_file"] = True
            elif line.startswith(b"deleted file mode"):
                cur["deleted"] = True
            elif line.startswith(b"rename from "):
                cur["rename_from"] = gitpath.c_unquote(line[len(b"rename from "):])
            elif line.startswith(b"rename to "):
                cur["new"] = gitpath.c_unquote(line[len(b"rename to "):])
                cur["old"] = cur["rename_from"]
            elif line.startswith(b"copy from "):
                # a copy (diff.renames=copies) keeps its source: the old path stays in the tree
                cur["old"] = gitpath.c_unquote(line[len(b"copy from "):])
                cur["copy"] = True
            elif line.startswith(b"copy to "):
                cur["new"] = gitpath.c_unquote(line[len(b"copy to "):])
            elif line.startswith(b"GIT binary patch") or line.startswith(b"Binary files "):
                cur["binary"] = True
        for f in files:
            old = f["old"].decode("utf-8", "surrogateescape") if f["old"] else None
            new = f["new"].decode("utf-8", "surrogateescape") if f["new"] else None
            if f["binary"]:
                self.patch_binary.append(new or old)
                if new and old and new != old and not f["copy"]:
                    self.patched[old] = None
                if new:
                    self.unapplied[new] = "binary in the patch; its post-image is not reconstructed"
                continue
            if f["deleted"] and old:
                self.patched[old] = None
                continue
            base = b"" if (f["new_file"] or old is None) else self.head_content(old)
            if base is None:
                self.unapplied[new or old] = "the patch's base file is not at the head"
                continue
            # a copy's source keeps every line the copy leaves out, so those are not removed text
            out, err = self._apply_hunks(base, f["hunks"], new, record_removed=not f["copy"])
            if err:
                self.unapplied[new or old] = err
                continue
            if old and new and old != new and not f["copy"]:
                self.patched[old] = None
            self.patched[new] = out

    def _apply_hunks(self, base, hunks, path, record_removed=True):
        # Residuals: a file with no hunks and no final newline (a pure rename, or a pure binary copy, which has no
        # `GIT binary patch` line) comes back with a newline added, and a plain binary modification (no ---/+++
        # lines) is never marked unapplied, so its content is the head's. No quote is read from binary text, and
        # the disclosure scan reads the index itself, so no scanner misses a hit through them.
        src = base.split(b"\n")
        no_eol_src = not base.endswith(b"\n") and base != b""
        if base.endswith(b"\n"):
            src = src[:-1]
        out = []
        pos = 0
        no_eol_out = no_eol_src
        for h in hunks:
            start = h["old"] - 1 if h["old"] > 0 else 0
            if start < pos:
                return None, "overlapping hunks"
            out.extend(src[pos:start])
            pos = start
            new_no = h["new"]
            prev = None
            for line in h["lines"]:
                tag, text = line[:1], line[1:]
                if tag == b"\\":
                    if prev == b"+" or prev == b" ":
                        no_eol_out = True
                    continue
                if tag in (b" ", b"-"):
                    if pos >= len(src) or src[pos] != text:
                        return None, "the patch does not apply at the head (hunk at -%d)" % h["old"]
                    if tag == b"-" and record_removed:
                        self.removed_lines.append((path, pos + 1, text.decode("utf-8", "replace")))
                    pos += 1
                    if tag == b" ":
                        out.append(text)
                        new_no += 1
                        no_eol_out = False if prev is None else no_eol_out
                elif tag == b"+":
                    out.append(text)
                    self.added_lines.append((path, new_no, text.decode("utf-8", "replace")))
                    new_no += 1
                    no_eol_out = False
                prev = tag
        out.extend(src[pos:])
        body = b"\n".join(out)
        if out and not (no_eol_out and pos >= len(src)):
            body += b"\n"
        return body, None

    def exists(self, path):
        if path.endswith("/"):
            return any(p.startswith(path) for p in self.paths())
        if path in self.patched:
            return self.patched[path] is not None
        if path in self.unapplied:
            return True
        return self._git("cat-file", "-e", "%s:%s" % (self.head, path), ok_fail=True) is not None

    def content(self, path):
        if path in self.patched:
            return self.patched[path]
        return self.head_content(path)

    def paths(self):
        if self._paths is None:
            listed = self._git("ls-tree", "-r", "--name-only", "-z", self.head).split(b"\0")
            s = {p.decode("utf-8", "surrogateescape") for p in listed if p}
            for p, c in self.patched.items():
                if c is None:
                    s.discard(p)
                else:
                    s.add(p)
            s.update(self.unapplied)
            self._paths = sorted(s)
        return self._paths

    def id_paths(self):
        """The paths an owed or future id is looked up in: the --ids-head tree when given, else the head (with the
        patch)."""
        if self.ids is None or "ids" in DISABLE:
            return self.paths()
        if self._ids_paths is None:
            listed = self._git("ls-tree", "-r", "--name-only", "-z", self.ids[1], repo=self.ids[0])
            self._ids_paths = sorted(p.decode("utf-8", "surrogateescape") for p in listed.split(b"\0") if p)
        return self._ids_paths

    def deleted(self):
        """(path, by) for each file the patch deletes, then each a commit in --range-base..head deletes."""
        if "deleted" in DISABLE:
            return []
        out = [(p, "the patch") for p, c in self.patched.items() if c is None]
        if self.range_base is not None:
            if self._range_deleted is None:
                # --no-renames: a renumbered item's old name is a deletion; no signature lines on stdout
                listed = self._git("log", "--no-show-signature", "--no-renames", "--diff-filter=D", "--name-only",
                                   "-z", "--format=", "%s..%s" % (self.range_base, self.head))
                self._range_deleted = sorted({p.lstrip(b"\n").decode("utf-8", "surrogateescape")
                                              for p in listed.split(b"\0") if p.lstrip(b"\n")})
            out += [(p, "a commit in %s..%s" % (self.range_base[:12], self.head[:12])) for p in self._range_deleted]
        return out

    def resolve(self, token):
        """Paths the token names: exact, else every path ending in /token."""
        while token.startswith("./") or token.startswith("../"):
            token = token.split("/", 1)[1]
        if not token:
            return []
        if self.exists(token):
            return [token]
        if token.endswith("/"):  # a directory: every tree directory ending in /token
            found = set()
            for p in self.paths():
                i = ("/" + p).find("/" + token)
                if i >= 0:
                    found.add(p[:i + len(token)])
            return sorted(found)
        tail = "/" + token
        return [p for p in self.paths() if p.endswith(tail)]

    def grep_fixed(self, s, limit=3):
        """Locations of literal s: diff added lines first, then the post-image tree. git grep prints a non-ASCII name
        C-quoted, so a head location can read "docs/c\\303\\251.md":1 (C24 accepts both spellings)."""
        hits = []
        for path, no, text in self.added_lines:
            if s in text:
                hits.append("added line %s:%d" % (path, no))
                if len(hits) >= limit:
                    return hits
        if "removed" not in DISABLE:
            for path, no, text in self.removed_lines:
                if s in text:
                    hits.append("REMOVED line %s:%d (the head, before the patch)" % (path, no))
                    if len(hits) >= limit:
                        return hits
        args = ["grep", "-n", "-I", "-F", "-e", s, self.head, "--"]
        # `literal`: a patched name holding `*` or `?` excludes that file only, never another file's text
        excl = [":(exclude,literal)%s" % p for p in list(self.patched) + list(self.unapplied)]
        out = self._git(*(args + (["."] + excl if excl else [])), ok_fail=True)
        if out:
            for line in out.decode("utf-8", "replace").split("\n"):
                if line:
                    parts = line.split(":", 3)
                    hits.append("%s:%s" % (parts[1], parts[2]))
                    if len(hits) >= limit:
                        return hits
        for p, c in self.patched.items():
            if c is None:
                continue
            for i, line in enumerate(c.split(b"\n"), 1):
                if s.encode() in line:
                    hits.append("%s:%d (patched)" % (p, i))
                    if len(hits) >= limit:
                        return hits
        return hits

    def grep_wrapped(self, s, limit=3):
        """Multi-word s across a hard wrap (comment markers allowed at the wrap)."""
        words = s.split()
        if len(words) < 2 or "wrapped" in DISABLE:
            return []
        sep = r"(?:[ \t]*\n[ \t]*(?:#+|//+|\*|>+|-)?[ \t]*|[ \t]+)"
        rx = re.compile(sep.join(re.escape(w) for w in words).encode())
        key = max(words, key=len)
        cand = set()
        out = self._git("grep", "-l", "-I", "-F", "-e", key, self.head, "--", ok_fail=True)
        if out:
            for line in out.decode("utf-8", "replace").split("\n"):
                if line:
                    cand.add(line.split(":", 1)[1])
        cand.update(p for p, c in self.patched.items() if c is not None)
        hits = []
        for p in sorted(cand)[:400]:
            c = self.content(p)
            if c is None:
                continue
            m = rx.search(c)
            if m:
                hits.append("%s:%d (across a line wrap)" % (p, c[:m.start()].count(b"\n") + 1))
                if len(hits) >= limit:
                    break
        return hits


# ------------------------------------------------------------------ extraction

HEX_RX = re.compile(r"(?<![0-9A-Za-z])([0-9a-f]{7,64})(?![0-9A-Za-z])")
PATH_RX = re.compile(
    r"(?<![\w/.@+-])((?:\.\.?/)*(?:[\w.@+-]+/)+(?:[\w.@+-]*[\w@+-])?|[\w@+-][\w.@+-]*\.(?:%s))"
    r"(?::(\d+)(?:\s*[-–,]\s*(\d+))?)?(?![\w/])" % "|".join(PATH_EXTS))
OWED_RX = re.compile(r"(?<![\w/-])(?:[\w-]+/)*?(t\d+|phase-\d+)/(\d{2,3})(?![\w/])")
FUTURE_RX = re.compile(r"(?<![\w/-])(?:docs/)?future/(\d{4})(?![\w/-])")
RULING_RX = re.compile(r"(?<![\w-])(rr-[a-z0-9]+(?:-[a-z0-9]+)+)(?![\w])")
TRAILER_RX = re.compile(r"^Ruling:\s*(.+)$", re.M)
PR_RX = re.compile(r"(?<![\w&])#(\d{2,5})\b")
BACKTICK_RX = re.compile(r"`([^`\n]+)`")
DQUOTE_RX = re.compile(r"\"([^\"]+)\"|“([^”]+)”", re.S)
COUNT_RX = re.compile(r"\b\d+ of \d+\b|\b\d+/\d+\b")
HASH64_RX = re.compile(r"(?<![0-9A-Fa-f])[0-9a-fA-F]{64}(?![0-9A-Fa-f])")
# One side of a git ref: a remote-tracking or full ref name, an abbreviated commit, HEAD or main; ~N/^N allowed.
REV_RX = re.compile(r"(?:(?:refs|origin)/[\w./@+-]*[\w@+-]|[0-9a-f]{7,40}|HEAD|main)(?:[~^]\d*)*")


def ref_sides(tok):
    """The revisions a token names when it is a git ref (`origin/main`, `refs/tags/v1`) or a range (`A..B`,
    `A...B`), else None. A path such as `../docs/x.md` or `docs/a..b.md` is not a ref."""
    if "ref" in DISABLE:
        return None
    m = re.fullmatch(r"(.+?)\.\.\.?(.+)", tok)
    sides = (m.group(1), m.group(2)) if m else (tok,)
    if not m and not re.match(r"(?:refs|origin)/", tok):
        return None
    return sides if all(REV_RX.fullmatch(x) for x in sides) else None


def is_hash(tok):
    return bool(HEX_RX.fullmatch(tok)) and re.search(r"[0-9]", tok) and re.search(r"[a-f]", tok)


def items_of(text):
    """(kind, value, extra) quoted items in reading order, de-duplicated."""
    seen, items = set(), []

    def add(kind, value, extra=None):
        key = (kind, value, extra)
        if key not in seen:
            seen.add(key)
            items.append(key)

    covered = []  # spans already consumed by backticks/quotes as a whole
    for m in BACKTICK_RX.finditer(text):
        v = m.group(1).strip()
        pm = PATH_RX.fullmatch(v)
        om, fm = OWED_RX.fullmatch(v), FUTURE_RX.fullmatch(v)
        if om:
            add("owed", "%s/%s" % (om.group(1), om.group(2)))
        elif fm:
            add("future", fm.group(1))
        elif is_hash(v.rstrip(".…")):
            add("hash", v.rstrip(".…"))
        elif ref_sides(v):
            add("ref", v)
        elif pm:
            add("path", pm.group(1), (pm.group(2), pm.group(3)))
        else:
            add("literal", v, "backtick")
        covered.append(m.span())
    for m in DQUOTE_RX.finditer(text):
        v = " ".join((m.group(1) or m.group(2)).split())
        if v:
            add("literal", v, "quote")
    for m in TRAILER_RX.finditer(text):
        for rid in re.split(r"[\s,]+", m.group(1).strip()):
            if rid:
                add("ruling", rid)
    for m in RULING_RX.finditer(text):
        add("ruling", m.group(1))

    def in_backtick(pos):
        return any(a <= pos < b for a, b in covered)

    for m in HEX_RX.finditer(text):
        if is_hash(m.group(1)) and not in_backtick(m.start()):
            add("hash", m.group(1))
    for m in PATH_RX.finditer(text):
        if in_backtick(m.start()):
            continue
        pre = text[max(0, m.start() - 8):m.start()]
        p = m.group(1)
        if "://" in pre or p.startswith("//") or re.fullmatch(r"[\d/.]+", p) or OWED_RX.fullmatch(p) \
                or FUTURE_RX.fullmatch(p) or p.startswith("rr-"):
            continue
        if m.group(2) is None and ref_sides(p):
            add("ref", p)
            continue
        add("path", p, (m.group(2), m.group(3)))
    for m in OWED_RX.finditer(text):
        add("owed", "%s/%s" % (m.group(1), m.group(2)))
    for m in FUTURE_RX.finditer(text):
        add("future", m.group(1))
    return items


# ------------------------------------------------------------------ checks

def file_hashes(tree, hash_dirs, cited_paths):
    """sha256 -> where, over the patched files, the files the text cites, and --hash-dir files."""
    table = {}
    for p, c in tree.patched.items():
        if c is not None:
            table.setdefault(sha256_bytes(c), "%s (post-image)" % p)
    for p in cited_paths:
        c = tree.content(p)
        if c is not None:
            table.setdefault(sha256_bytes(c), p)
    for d in hash_dirs:
        for root, _, names in os.walk(d):
            for n in names:
                fp = os.path.join(root, n)
                try:
                    table.setdefault(sha256_file(fp), fp)
                except OSError:
                    pass
    return table


def id_verdict(tree, hits, gone, pattern):
    """An owed or future id: FOUND where its file is (in the --ids-head tree when given), else FOUND as deleted."""
    where = " (in the tree of %s)" % tree.ids[1][:12] if tree.ids else ""
    if hits:
        return "FOUND", ", ".join(hits) + where
    if gone:
        return "FOUND", "deleted: " + ", ".join("%s by %s" % g for g in gone)
    return "NOT FOUND", "no %s%s" % (pattern, where)


def check_item(tree, item, hashes):
    kind, value, extra = item
    if kind == "literal":
        hits = tree.grep_fixed(value)
        if not hits:
            hits = tree.grep_wrapped(value)
        return ("FOUND", "; ".join(hits)) if hits else ("NOT FOUND", "not in the diff's added lines nor the tree")
    if kind == "hash":
        h = value
        if "commit" not in DISABLE:
            full = tree._git("rev-parse", "--verify", "-q", h + "^{commit}", ok_fail=True)
            if full:
                full = full.decode().strip()
                anc = subprocess.run(["git", "-C", tree.repo, "merge-base", "--is-ancestor", full, tree.head],
                                     capture_output=True).returncode == 0
                return "FOUND", "commit %s (%s the head)" % (full, "ancestor of" if anc else "NOT an ancestor of")
        if "filehash" not in DISABLE:
            for sha, where in hashes.items():
                if sha.startswith(h):
                    return "FOUND", "sha256 of %s" % where
        hits = tree.grep_fixed(h)
        if hits:
            return "FOUND", "literal at " + "; ".join(hits)
        return "NOT FOUND", "no commit, no sha256 of a checked file, no literal in diff or tree"
    if kind == "path":
        start, end = extra
        cands = tree.resolve(value)
        if not cands and start is None and "ref" not in DISABLE:
            for ref in ("refs/heads/" + value, "refs/remotes/origin/" + value):
                if tree._git("rev-parse", "--verify", "-q", ref + "^{commit}", ok_fail=True):
                    return "FOUND", "no such path; the git branch %s" % ref
        if not cands:
            return "NOT FOUND", "no such path at the head%s" % (" (with the patch)" if tree.patched else "")
        if start is None:
            return "FOUND", ", ".join(cands[:5]) + (" (+%d more)" % (len(cands) - 5) if len(cands) > 5 else "")
        a = int(start)
        b = int(end) if end else a
        if b < a:
            a, b = b, a
        notes, any_ok = [], False
        for p in cands[:5]:
            if p in tree.unapplied:
                notes.append("%s: UNCHECKED (%s)" % (p, tree.unapplied[p]))
                continue
            c = tree.content(p)
            lines = c.decode("utf-8", "replace").split("\n") if c is not None else []
            if c is not None and c.endswith(b"\n"):
                lines = lines[:-1]
            if "lines" not in DISABLE and b > len(lines):
                notes.append("%s has %d lines" % (p, len(lines)))
                continue
            any_ok = True
            shown = " | ".join(l.strip()[:160] for l in lines[a - 1:min(b, a + 2)])
            notes.append("%s:%d%s = %s" % (p, a, "-%d" % b if b != a else "", shown))
        if any_ok:
            return "FOUND", "; ".join(notes)
        if all("UNCHECKED" in n for n in notes):
            return "UNCHECKED", "; ".join(notes)
        return "NOT FOUND", "; ".join(notes)
    if kind == "ref":
        shown = []
        for side in ref_sides(value) or (value,):
            full = tree._git("rev-parse", "--verify", "-q", side + "^{commit}", ok_fail=True)
            if not full:
                return "NOT FOUND", "no such ref or commit in the repository: %s" % side
            shown.append("%s = %s" % (side, full.decode().strip()[:12]))
        return "FOUND", "git ref: " + ", ".join(shown)
    if kind == "owed" and "owed" not in DISABLE:
        t, nn = value.split("/")
        rx = re.compile(r"/owed/%s/%s-[^/]+\.md$" % (re.escape(t), nn))
        return id_verdict(tree, [p for p in tree.id_paths() if rx.search(p)],
                          [(p, by) for p, by in tree.deleted() if rx.search(p)], "docs/prds/*/owed/%s/%s-*.md" % (t, nn))
    if kind == "owed":
        return "FOUND", "(check disabled)"
    if kind == "future":
        rx = re.compile(r"docs/future/%s-[^/]+\.md$" % value)
        return id_verdict(tree, [p for p in tree.id_paths() if rx.match(p)],
                          [(p, by) for p, by in tree.deleted() if rx.match(p)], "docs/future/%s-*.md" % value)
    if kind == "ruling":
        if "ruling" in DISABLE:
            return "FOUND", "(check disabled)"
        rx = re.compile(r"^\|\s*%s\s*\|" % re.escape(value), re.M)
        hits = []
        for p in tree.paths():
            if p.startswith("docs/decisions/pending/") and p.endswith(".md") or p == "docs/decisions/rulings.md":
                c = tree.content(p)
                if c is None:
                    continue
                for m in rx.finditer(c.decode("utf-8", "replace")):
                    hits.append("%s:%d" % (p, c[:m.start()].count(b"\n") + 1))
        if len(hits) == 1:
            return "FOUND", "fragment row " + hits[0]
        if hits:
            return "FOUND", "%d fragment rows (expected one): %s" % (len(hits), ", ".join(hits))
        return "NOT FOUND", "no `| %s |` row in docs/decisions/pending/*.md or rulings.md" % value
    die("unknown kind " + kind)


def word_check(path, pattern, word):
    args = [GREP, "-n", "-i"] + (["-w"] if word else []) + ["-E", pattern, path]
    r = subprocess.run(args, capture_output=True, env={"LC_ALL": "C"})
    if r.returncode == 2:
        die("grep: " + r.stderr.decode(errors="replace"))
    return [l for l in r.stdout.decode("utf-8", "replace").split("\n") if l]


def run(args, w):
    tree = Tree(args.repo, args.head, args.diff, getattr(args, "range_base", None),
                (args.ids_repo, args.ids_head) if getattr(args, "ids_repo", None) else None)
    me = os.path.abspath(__file__)
    w("# check-change-text.py sha256 %s\n" % sha256_file(me))
    w("# run %s\n" % now_label())
    w("# repo %s; head %s\n" % (os.path.abspath(args.repo), tree.head))
    if args.diff:
        w("# staged patch %s sha256 %s: path:line resolved against the head WITH this patch applied "
          "(in memory)\n" % (args.diff, sha256_file(args.diff)))
        for p, why in sorted(tree.unapplied.items()):
            w("# patch file not reconstructed: %s (%s)\n" % (p, why))
    else:
        w("#\n# !!! PATH:LINE CHECKED AGAINST THE HEAD %s ONLY. A text written BEFORE its commit must be run with\n"
          "# !!! --diff <the staged patch>, or its path:line cites to the commit's own changes read wrong.\n#\n"
          % tree.head)
    if tree.ids:
        w("# owed and future ids looked up in %s at %s (not the head)\n" % (tree.ids[0], tree.ids[1]))
    if tree.range_base:
        w("# an owed or future id whose file a commit in %s..%s deletes reads FOUND as deleted\n"
          % (tree.range_base, tree.head))
    for d in args.hash_dir or []:
        w("# --hash-dir %s (file sha256s compared with the text's hashes)\n" % d)
    for t in args.text:
        w("# text %s sha256 %s\n" % (t, sha256_file(t)))
    w("#\n# FOUND means the quoted string, hash, path or id EXISTS where printed. It does not mean the sentence\n"
      "# around it is true. The word check and the prompt are prompts to re-read, not detectors.\n")

    w("\n## 1. Word check (a prompt to re-read, not a detector)\n")
    for t in args.text:
        a = word_check(t, WORD_PATTERN, True)
        b = word_check(t, ABSENCE_PATTERN, False)
        w("\n### %s: word pattern: %d hit lines\n" % (t, len(a)))
        w("".join(l + "\n" for l in a))
        w("\n### %s: absence pattern: %d hit lines\n" % (t, len(b)))
        w("".join(l + "\n" for l in b))

    w("\n## 2. Quote check\n")
    not_found = []
    totals = {"FOUND": 0, "NOT FOUND": 0, "UNCHECKED": 0}
    for t in args.text:
        with open(t, encoding="utf-8", errors="replace") as f:
            text = f.read()
        items = items_of(text)
        cited = [p for k, v, _ in items if k == "path" for p in tree.resolve(v)[:5]]
        hashes = file_hashes(tree, args.hash_dir or [], cited)
        w("\n### %s: %d items\n" % (t, len(items)))
        for item in items:
            verdict, where = check_item(tree, item, hashes)
            totals[verdict] += 1
            kind, value, extra = item
            shown = value
            if kind == "path" and extra and extra[0]:
                shown += ":" + extra[0] + ("-" + extra[1] if extra[1] else "")
            label = "%s (%s)" % (kind, extra) if kind == "literal" else kind
            w("%-9s  %-17s %s  ->  %s\n" % (verdict, label, shown, where))
            if verdict != "FOUND":
                not_found.append("%s: %s %s %s (%s)" % (t, verdict, label, shown, where))
        prs = sorted(set(PR_RX.findall(text)), key=int)
        if prs:
            w("NOT CHECKED (needs the network): PR/issue numbers %s\n" % ", ".join("#" + p for p in prs))
    w("\nTotals: FOUND %d · NOT FOUND %d · UNCHECKED %d\n" % (totals["FOUND"], totals["NOT FOUND"], totals["UNCHECKED"]))

    w("\n## 3. Prompt, not a detector: artifact hashes and N-of-N counts belong in a record text\n")
    for t in args.text:
        with open(t, encoding="utf-8", errors="replace") as f:
            lines = f.read().split("\n")
        for i, line in enumerate(lines, 1):
            found = HASH64_RX.findall(line) + COUNT_RX.findall(line)
            if found:
                w("%s:%d: %s   [%s]\n" % (t, i, line.strip()[:200], ", ".join(found)))

    w("\n## NOT FOUND / UNCHECKED list (all texts, as it comes)\n")
    w("".join(l + "\n" for l in not_found) or "(none)\n")
    return totals, not_found


# ------------------------------------------------------------------ self-test

def selftest(out_dir, repro_dir):
    out_dir = os.path.abspath(out_dir)
    os.makedirs(out_dir, exist_ok=True)
    repo = os.path.join(out_dir, "fixture-repo")
    if os.path.exists(repo):
        die("self-test: %s exists; give a fresh --out (this script never deletes)" % repo)
    os.makedirs(repo)
    env = dict(os.environ, GIT_DIR=os.path.join(repo, ".git"), GIT_WORK_TREE=repo, GIT_CONFIG_GLOBAL="/dev/null",
               GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t.invalid",
               GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t.invalid",
               GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z", LC_ALL="C")

    def g(*a, inp=None):
        r = subprocess.run(["git"] + list(a), cwd=repo, env=env, capture_output=True, input=inp)
        if r.returncode != 0:
            die("self-test git %s: %s" % (a, r.stderr.decode(errors="replace")))
        return r.stdout.decode().strip()

    def write(rel, data, base=repo):
        p = os.path.join(base, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(data)
        return p

    g("init", "-q", "-b", "main")
    g("config", "commit.gpgsign", "false")
    g("config", "core.hooksPath", os.path.join(out_dir, "no-hooks"))
    write("docs/a.md", "line one\nline two\nthe anchor is printed here\nline four\n# a comment that wraps\n"
                       "# across two lines\nline seven\n")
    write("docs/b.txt", "unchanged evidence bytes\n")
    write("docs/decisions/pending/x.md", "| Id | Date | Decision |\n|---|---|---|\n"
                                         "| rr-good-ruling-1 | 2026-01-01 | Kept. |\n")
    write("docs/prds/rr/owed/t1/01-a-thing.md", "# owed\n")
    write("docs/prds/rr/owed/t1/101-a-later-thing.md", "# owed\n")
    write("docs/future/0042-a-future.md", "# future\n")
    write("docs/sp ace.md", "keep me\nremove me\nkeep too\n")
    write("docs/n\u00e9.md", "a renamed page\n")
    write("docs/c\u00e9.md", "a copied page\n")
    cp_src = "".join("copy source line %d\n" % i for i in range(1, 9))
    write("docs/cp-src.md", cp_src.replace("line 5\n", "line 5\nleft out of the copy\n"))
    g("add", "-A")
    g("commit", "-q", "-m", "base")
    base_sha = g("rev-parse", "HEAD")
    g("update-ref", "refs/remotes/origin/main", base_sha)
    g("update-ref", "refs/remotes/origin/feat/x", base_sha)
    # Two later commits: one files owed t1/05 and future/0050 (a tree that holds ids the base lacks, as a trial merge
    # holds ids filed on main after a fork), the next deletes both (a range that deletes them). Its tree is the base's.
    write("docs/prds/rr/owed/t1/05-gone.md", "# owed\n")
    write("docs/future/0050-gone.md", "# future\n")
    g("add", "-A")
    g("commit", "-q", "-m", "files two")
    filed_sha = g("rev-parse", "HEAD")
    g("rm", "-q", "docs/prds/rr/owed/t1/05-gone.md", "docs/future/0050-gone.md")
    g("commit", "-q", "-m", "deletes two")
    range_head = g("rev-parse", "HEAD")
    b_sha256 = sha256_bytes(b"unchanged evidence bytes\n")
    # The staged change: docs/a.md gains line 8, docs/new.md is added.
    write("docs/a.md", "line one\nline two\nthe anchor is printed here\nline 4 renamed\n# a comment that wraps\n"
                       "# across two lines\nline seven\nline eight only after the patch\n")
    write("docs/new.md", "brand new file\n")
    g("add", "-N", "docs/new.md")
    patch = g("diff", "--binary")
    patch_path = write("staged.patch", patch + "\n", base=out_dir)
    # A second patch adds only a file named `docs/*`, a name git would read as a pattern matching all of docs/.
    write("docs/*", "a file named like a pattern\n")
    g("--literal-pathspecs", "add", "-N", "docs/*")
    star_patch = write("star.patch", g("--literal-pathspecs", "diff", "--binary", "--", "docs/*") + "\n",
                       base=out_dir)
    # A third patch edits a name holding a space, which git ends with a TAB on its ---/+++ lines.
    write("docs/sp ace.md", "keep me\nkeep too\n")
    spaced_patch = write("spaced.patch", g("--literal-pathspecs", "diff", "--binary", "--", "docs/sp ace.md") + "\n",
                         base=out_dir)
    # A fourth patch is a pure rename of a non-ASCII name: no ---/+++ lines, and git C-quotes its rename lines.
    g("mv", "docs/n\u00e9.md", "docs/n\u00f6.md")
    renamed_patch = write("renamed.patch", g("-c", "core.quotepath=true", "diff", "--cached", "-M", "--binary",
                                             "--", "docs/n\u00e9.md", "docs/n\u00f6.md") + "\n", base=out_dir)
    # A fifth patch is a pure copy of a non-ASCII name (diff.renames=copies): no ---/+++ lines, C-quoted copy lines.
    write("docs/c\u00f6.md", "a copied page\n")
    g("add", "docs/c\u00f6.md")
    copied_patch = write("copied.patch", g("-c", "core.quotepath=true", "diff", "--cached", "-C", "-C", "--binary",
                                           "--", "docs/c\u00e9.md", "docs/c\u00f6.md") + "\n", base=out_dir)
    # A sixth patch is a copy that leaves out one of its source's lines; the source keeps that line.
    write("docs/cp-dst.md", cp_src)
    g("add", "docs/cp-dst.md")
    copy_edit_patch = write("copy-edit.patch", g("diff", "--cached", "-C", "-C", "--binary", "--", "docs/cp-src.md",
                                                 "docs/cp-dst.md") + "\n", base=out_dir)
    # A seventh patch deletes owed t1/01 and future/0042.
    g("rm", "-q", "--cached", "docs/prds/rr/owed/t1/01-a-thing.md", "docs/future/0042-a-future.md")
    del_patch = write("del.patch", g("diff", "--cached", "--binary", "--", "docs/prds/rr/owed/t1/01-a-thing.md",
                                     "docs/future/0042-a-future.md") + "\n", base=out_dir)
    # The fixture's work tree stays dirty; the checks read the commit, never the work tree.

    good = write("good.txt", (
        "Subject line\n\nThe file `docs/a.md` line 3 (`docs/a.md:3`) says \"the anchor is printed here\".\n"
        "Line `docs/a.md:8` exists only with the patch; docs/new.md too.\n"
        "Base commit %s; evidence docs/b.txt sha256 %s.\n"
        "Quote across a wrap: \"a comment that wraps across two lines\".\n"
        "Owed t1/01, t1/101 and future/0042 exist.\n"
        "It used to say \"line four\"; see `docs/prds/` and `owed/t1/`, rr/t1/01, ../docs/b.txt.\n"
        "\nRuling: rr-good-ruling-1\n") % (base_sha[:10], b_sha256[:16]),
        base=out_dir)
    bad = write("bad.txt", (
        "Subject\n\nSee `docs/a.md:99`, docs/missing.md and commit deadbeef1234567.\n"
        "The sha256 is 0123456789abcdef0123.\n"
        "It said \"never written anywhere\". Owed t1/02, future/0043.\n\nRuling: rr-bad-ruling-9\n"),
        base=out_dir)
    refs = write("refs.txt", "Subject\n\nCut from `origin/main`; the range origin/main..%s; the branch feat/x; "
                             "not origin/no-such-branch.\n" % base_sha[:8], base=out_dir)
    star = write("star.txt", "Subject\n\nIt says \"unchanged evidence bytes\".\n", base=out_dir)
    spaced = write("spaced.txt", "Subject\n\nIt used to say \"remove me\".\n", base=out_dir)
    renamed = write("renamed.txt", "Subject\n\nIt says \"a renamed page\".\n", base=out_dir)
    copied = write("copied.txt", "Subject\n\nIt says \"a copied page\".\n", base=out_dir)
    copy_edit = write("copy-edit.txt", "Subject\n\nIt used to say \"left out of the copy\".\n", base=out_dir)
    gone_ids = write("gone-ids.txt", "Subject\n\nIt retires owed t1/05 and future/0050.\n", base=out_dir)
    del_ids = write("del-ids.txt", "Subject\n\nIt retires owed t1/01 and future/0042.\n", base=out_dir)
    words = write("words.txt", (
        "Only the first run passed.\nthe re-run passed everything: 1258 of 1258.\n"
        "The rootdisk.raw anchor was not recorded.\nhash %s\n") % ("ab" * 32), base=out_dir)

    def go(tag, texts, diff, head=None, range_base=None, ids=(None, None)):
        ns = argparse.Namespace(repo=repo, head=head or base_sha, text=texts, diff=diff, hash_dir=[],
                                range_base=range_base, ids_repo=ids[0], ids_head=ids[1])
        path = os.path.join(out_dir, "selftest-%s-%s.txt" % (tag, "-".join(sorted(DISABLE)) or "all"))
        with open(path, "w") as f:
            totals, nf = run(ns, f.write)
        with open(path) as f:
            return totals, nf, f.read()

    results = []

    def case(name, cond):
        results.append((name, bool(cond)))

    def line_for(body, needle):
        sec = body.split("## 2. Quote check")[1].split("\nTotals:")[0]
        return next((l for l in sec.split("\n") if needle in l and
                     l.startswith(("FOUND", "NOT FOUND", "UNCHECKED"))), "")

    def cases():
        totals, nf, body = go("good", [good], patch_path)
        case("C1 good text, patch applied: every item FOUND (exit 0)", totals["NOT FOUND"] == 0 and
             totals["UNCHECKED"] == 0)
        case("C2 path:line printed with the line's text", "docs/a.md:3 = the anchor is printed here" in body)
        case("C3 commit found and reported as an ancestor", "commit %s (ancestor of the head)" % base_sha in body)
        case("C4 file sha256 prefix found", "sha256 of docs/b.txt" in body)
        case("C5 quote found across a hard wrap", "(across a line wrap)" in line_for(body, "a comment that wraps"))
        case("C6 ruling id has its fragment row", "fragment row docs/decisions/pending/x.md:3" in body)
        case("C15 a quote of text the patch removes is found in its REMOVED line",
             "REMOVED line docs/a.md:4" in line_for(body, "line four"))
        case("C16 directory paths found", line_for(body, " docs/prds/ ").startswith("FOUND") and
             line_for(body, " owed/t1/ ").startswith("FOUND"))
        case("C17 track-prefixed owed ref rr/t1/01 is checked as owed t1/01, not as a missing path",
             line_for(body, "owed              t1/01").startswith("FOUND") and not line_for(body, "rr/t1/01"))
        case("C19 three-digit owed id t1/101 is checked as owed, not as a missing path",
             line_for(body, "owed              t1/101").startswith("FOUND") and not line_for(body, "path              t1/101"))
        case("C18 ../ link resolved", line_for(body, " ../docs/b.txt ").startswith("FOUND"))
        totals, nf, body = go("refs", [refs], None)
        case("C26 a git ref is checked as a ref, not a path: `origin/main` and the range origin/main..<sha> are "
             "FOUND as refs", line_for(body, "ref               origin/main ").startswith("FOUND")
             and line_for(body, "ref               origin/main..").startswith("FOUND"))
        case("C27 a token the tree lacks that names a branch (feat/x) is FOUND as that branch",
             "the git branch refs/remotes/origin/feat/x" in line_for(body, " feat/x "))
        case("C28 a ref that does not resolve is NOT FOUND as a ref, not as a path",
             line_for(body, "ref               origin/no-such-branch ").startswith("NOT FOUND"))
        totals, nf, body = go("star", [star], star_patch)
        star_line = line_for(body, "unchanged evidence bytes")
        case("C20 a patched name holding `*` hides no other file: docs/b.txt's line is found as written, not only "
             "by the wrap search", "docs/b.txt:1" in star_line and "across a line wrap" not in star_line)
        saved = os.environ.get("GIT_LITERAL_PATHSPECS")
        os.environ["GIT_LITERAL_PATHSPECS"] = "1"
        try:
            totals, nf, body = go("good-literal-env", [good], patch_path)
        finally:
            if saved is None:
                os.environ.pop("GIT_LITERAL_PATHSPECS")
            else:
                os.environ["GIT_LITERAL_PATHSPECS"] = saved
        four = line_for(body, "line four")
        case("C21 as C15 under an inherited GIT_LITERAL_PATHSPECS=1: the head's copy of a patched file is still "
             "excluded, so text the patch removes is found only in its REMOVED line, never as the head's line",
             "REMOVED line docs/a.md:4" in four and "; docs/a.md:4" not in four)
        totals, nf, body = go("spaced", [spaced], spaced_patch)
        gone = line_for(body, "remove me")
        case("C22 a patched name holding a space is read without git's trailing TAB: text the patch removes is "
             "found only in its REMOVED line, never as the head's line",
             "REMOVED line docs/sp ace.md:2" in gone and "; docs/sp ace.md:2" not in gone
             and "not reconstructed" not in body)
        totals, nf, body = go("renamed", [renamed], renamed_patch)
        moved = line_for(body, "a renamed page")
        case("C23 a pure rename of a non-ASCII name is read through git's C-quoted rename lines: the text is found "
             "under the new name, never as the head's old one",
             "docs/n\u00f6.md:1" in moved and "docs/n\u00e9.md:1" not in moved and "not reconstructed" not in body)
        totals, nf, body = go("copied", [copied], copied_patch)
        both = line_for(body, "a copied page")
        case("C24 a pure copy of a non-ASCII name is read through git's C-quoted copy lines: the text is found under "
             "the new name, and the source stays in the tree",
             "docs/c\u00f6.md:1 (patched)" in both and "not reconstructed" not in body
             # the head's own match: git grep prints a non-ASCII name C-quoted
             and ("docs/c\u00e9.md:1" in both or '"docs/c\\303\\251.md":1' in both))
        totals, nf, body = go("copy-edit", [copy_edit], copy_edit_patch)
        left = line_for(body, "left out of the copy")
        case("C25 a copy that leaves out a line of its source: that line is not text the patch removed; it is found "
             "only in the source, which keeps it",
             "copy from docs/cp-src.md" in open(copy_edit_patch).read() and "REMOVED line" not in left
             and "docs/cp-src.md:6" in left and "not reconstructed" not in body)
        # owed and future ids: deleted by the range or the patch, or looked up in another tree; both modes
        def both_ids(body, a, b, says):
            la, lb = line_for(body, " " + a + " "), line_for(body, " " + b + " ")
            return la.startswith("FOUND") and lb.startswith("FOUND") and says in la and says in lb
        totals, nf, body = go("gone-range-staged", [gone_ids], patch_path, range_head, base_sha)
        case("C29 staged (--diff): an owed and a future id whose files a commit in --range-base..head deletes are "
             "FOUND as deleted", both_ids(body, "t1/05", "0050", "by a commit in"))
        totals, nf, body = go("gone-range-post", [gone_ids], None, range_head, base_sha)
        case("C30 post (no --diff): an owed and a future id whose files a commit in --range-base..head deletes are "
             "FOUND as deleted", both_ids(body, "t1/05", "0050", "by a commit in"))
        totals, nf, body = go("gone-patch", [del_ids], del_patch)
        case("C31 staged (--diff): an owed and a future id whose files the patch deletes are FOUND as deleted",
             both_ids(body, "t1/01", "0042", "by the patch"))
        totals, nf, body = go("ids-tree-post", [gone_ids], None, ids=(repo, filed_sha))
        case("C32 post (no --diff) with --ids-repo/--ids-head: an owed and a future id the head lacks are FOUND in "
             "that tree", both_ids(body, "t1/05", "0050", "(in the tree of %s)" % filed_sha[:12]))
        filed_tree = g("rev-parse", filed_sha + "^{tree}")
        totals, nf, body = go("ids-tree-staged", [gone_ids], patch_path, ids=(repo, filed_tree))
        case("C33 staged (--diff) with --ids-head a tree (the merge with the patch): an owed and a future id the head "
             "lacks are FOUND in that tree", both_ids(body, "t1/05", "0050", "(in the tree of %s)" % filed_tree[:12]))
        totals, nf, body = go("good-headonly", [good], None)
        case("C7 without --diff: the LOUD head-only line is printed", "!!! PATH:LINE CHECKED AGAINST THE HEAD" in body)
        case("C8 without --diff: docs/a.md:8 is NOT FOUND (exists only with the patch)",
             line_for(body, "docs/a.md:8").startswith("NOT FOUND"))
        totals, nf, body = go("bad", [bad], patch_path)
        bad_expect = ["docs/a.md:99", "docs/missing.md", "deadbeef1234567", "0123456789abcdef0123",
                      "never written anywhere", "t1/02", "0043", "rr-bad-ruling-9"]
        for n in bad_expect:
            case("C9 bad item NOT FOUND: %s" % n, line_for(body, " " + n).startswith("NOT FOUND"))
        case("C10 bad text: exit code would be 1 (NOT FOUND count %d)" % totals["NOT FOUND"],
             totals["NOT FOUND"] >= len(bad_expect))
        totals, nf, body = go("words", [words], None)
        sec = body.split("## 1. Word check")[1].split("## 2. Quote check")[0]
        case("C11 word check flags 'Only'", "1:Only the first run passed." in sec)
        case("C12 absence pattern flags G8's sentence", "3:The rootdisk.raw anchor was not recorded." in sec)
        case("C13 H8 STATED CASE: 'passed everything' is NOT flagged by the approved pattern (-w every)",
             "2:the re-run passed everything" not in sec)
        prompt = body.split("## 3. Prompt")[1]
        case("C14 prompt flags '1258 of 1258' and a 64-hex hash", "1258 of 1258" in prompt and "ab" * 32 in prompt)

    cases()
    controls = [("lines", "C9 bad item NOT FOUND: docs/a.md:99"), ("commit", "C3"), ("filehash", "C4"),
                ("wrapped", "C5"), ("ruling", "C9 bad item NOT FOUND: rr-bad-ruling-9"),
                ("patch", "C1"), ("owed", "C9 bad item NOT FOUND: t1/02"), ("removed", "C15"), ("ref", "C26"),
                ("ref", "C27"), ("ref", "C28"), ("deleted", "C29"), ("deleted", "C30"), ("deleted", "C31"),
                ("ids", "C32"), ("ids", "C33")]
    control_results = []
    for mech, prefix in controls:
        saved = list(results)
        results.clear()
        DISABLE.clear()
        DISABLE.add(mech)
        cases()
        failed = [n for n, ok in results if n.startswith(prefix) and not ok]
        control_results.append(("CONTROL %s disabled -> %s FAILS" % (mech, prefix), bool(failed)))
        results.clear()
        results.extend(saved)
    DISABLE.clear()

    me = os.path.abspath(__file__)
    print("# check-change-text.py sha256 %s — self-test, %s" % (sha256_file(me), now_label()))
    print("# fixtures under %s (fixture repo GIT_DIR=%s)" % (out_dir, env["GIT_DIR"]))
    ok_all = True
    for name, ok in results + control_results:
        ok_all = ok_all and ok
        print("%s  %s" % ("PASS" if ok else "FAIL", name))
    print("SELF-TEST: %s" % ("PASS" if ok_all else "FAIL"))
    return 0 if ok_all else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--repo", default=".")
    ap.add_argument("--head")
    ap.add_argument("--text", action="append")
    ap.add_argument("--diff")
    ap.add_argument("--hash-dir", action="append")
    ap.add_argument("--range-base")
    ap.add_argument("--ids-repo")
    ap.add_argument("--ids-head")
    ap.add_argument("--out", required=True)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        sys.exit(selftest(args.out, None))
    if not args.head or not args.text:
        die("--head and at least one --text are required")
    if bool(args.ids_repo) != bool(args.ids_head):
        die("--ids-repo and --ids-head go together")
    if os.path.exists(args.out):
        die("--out %s exists; this script never overwrites" % args.out)
    with open(args.out, "w") as f:
        totals, nf = run(args, f.write)
    print("check-change-text: wrote %s sha256 %s (FOUND %d, NOT FOUND %d, UNCHECKED %d)"
          % (args.out, sha256_file(args.out), totals["FOUND"], totals["NOT FOUND"], totals["UNCHECKED"]))
    sys.exit(1 if (totals["NOT FOUND"] or totals["UNCHECKED"]) else 0)


if __name__ == "__main__":
    main()
