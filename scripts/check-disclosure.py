#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# python3 >= 3.9, standard library only; run as `python3 -I scripts/check-disclosure.py ...`.
"""Disclosure scan: the bytes a commit, push or post will publish, judged line by line.

Scans each target for each class (an extended regex) and judges every matching
line by its class's RULE, which is code in this file, named by the class file's
third column:

  ruling-row          every rr- id on the line has its row (`| id |`) in
                      docs/decisions/rulings.md or docs/decisions/pending/*.md of
                      --tree; else a stop
  nextest-transcript  ruled only when the WHOLE line is `Nextest run ID <uuid>
                      with nextest profile: <name>` and it is an added line of a
                      file under a `results/transcripts/` folder; else a JUDGE
                      line, never a real hit (GitHub's attachment links carry a
                      uuid)
  tracked-path        a home or scratch path is a stop; a `~/` path in an added
                      transcript line is a JUDGE line; a line is ruled when
                      every `.claude/` path on it is repository-relative and
                      tracked by --tree; else a stop
  address-lane        ruled when the caller's address check passed
                      (--address-ok) and an address denylist is present; without
                      a denylist, a stop where it is required (git config
                      proxenos.addressDenylist required), a JUDGE line elsewhere;
                      a stop when the address check did not pass
  noreply             ruled when every address on the line is the
                      `Co-Authored-By:` noreply address on that trailer line, or
                      sits under a reserved name (RFC 2606 / RFC 6761: the
                      .invalid, .example, .test and .localhost names, and
                      example.com, .net, .org); else a stop
  role-word, judge    a JUDGE line: a reader rules
  stop                a stop
  desk-id, secret     a stop
  change-text-stop    a stop in a message or text file; ruled in added lines,
                      path names and binaries
A class with no rule, or an unknown one, is a stop on every match.

A REAL HIT is a stop the writer fixes before committing, with no round to anyone:
a home or scratch path; an address the address check refused; and a secret's
form (the desk-id rule's match too, which no tracked class uses). Each such line
is marked `real`; scripts/checks.sh and the commit-msg hook refuse on it. Every
other stop or JUDGE line is advisory at a commit: it is listed, and the commit
goes ahead. A stop line that is not a real hit (such as an address that is
neither reserved nor the noreply trailer, P6; infrastructure state in a message
or text, P11; tracked-path's last stop above, P4) fails scripts/checks.sh post,
which reads no answered file, so the text is reworded; and it fails range until
a maintainer's ruling answers it. A JUDGE line (such as a uuid, P2) is listed in
both and fails nothing.

Classes: the tracked class file (--classes, default disclosure-classes.tsv beside
this script), then the contributor's private list, same three columns:
$PROXENOS_DISCLOSURE_PATTERNS, else ~/.config/proxenos/disclosure-patterns.tsv.
A private class that takes a tracked class's name is exit 2. The report names the
private list's sha256 and class count, never its path or patterns. Where git
config proxenos.privatePatterns is `required` (a local key, never tracked), a
missing or empty list is exit 2, and where proxenos.privatePatterns.sha256 is
also set, a list with another hash is exit 2. Elsewhere a missing list is one
NOTICE line.

Targets:
  --commit SHA       its message, its added lines against its first parent, the
                     path names it adds, renames or copies, and the binary blobs
                     it adds or changes (grep -a); a merge commit: only what is
                     new against EVERY parent (git's combined diff)
  --range BASE..TIP  each commit in BASE..TIP, as --commit
  --staged           the index against HEAD: added lines, path names, and the binary blobs it stages
                     (grep -a, plus a decoded copy for UTF-16); --index-file FILE names the index git commit
                     is building (a temporary one for `commit <paths>` or `commit -a`)
  --patch FILE       a patch's added lines and the path names it adds or renames; a header that names
                     its path ambiguously (an unquoted name holding " b/" in a rename) is exit 2
  --message FILE     a commit message file (its place is `message`)
  --file FILE        a text to be published, such as a PR body (its place is its
                     file name)
For --commit, --range and --staged each file's lines are read from its own diff, named by its
name-status entry: a path is never parsed out of a diff header. Added lines of
scripts/disclosure-classes.tsv are not scanned (the file matches its own
classes); that path, by name, is the only exemption.

Public mode (`CI` set, or --public): the report and stdout carry class, place,
rule and counts only: never a matched line, a pattern, an address or a path of
this machine; a repository path that a class matches is shown by its sha256.

Exit: 0 = no stop and no JUDGE line; 1 = at least one; 2 = usage or input error,
an input with nothing to scan included ("nothing was scanned").
The report is deterministic (no clock, no temporary path) and never overwrites.

  check-disclosure.py --out FILE [--repo DIR] [--tree DIR] [--config-repo DIR]
                      [--classes TSV] [--address-ok] [--public] TARGETS...
  check-disclosure.py --test
"""
import argparse
import contextlib
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile

GREP = "/usr/bin/grep"
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
MAX_SHOWN = 400
HERE = os.path.dirname(os.path.abspath(__file__))


def _load_gitpath(tool):
    """scripts/gitpath.py, loaded from beside this file (run under -I, which puts no script directory on the path):
    the one reading of a C-quoted git path. Missing, unreadable or broken: exit 2 naming it, never a run
    without it."""
    import importlib.util
    p = os.path.join(HERE, "gitpath.py")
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


gitpath = _load_gitpath("check-disclosure")
SELF_EXEMPT = "scripts/disclosure-classes.tsv"
RULES = ("ruling-row", "nextest-transcript", "tracked-path", "address-lane", "noreply", "role-word", "judge",
         "stop", "desk-id", "secret", "change-text-stop")

# Written with one-letter classes so this file holds no literal its own classes match.
HOME_OR_SCRATCH = re.compile(r"(/U[s]ers/|/h[o]me/|[Cc]:\\[Uu]sers\\|/p[r]ivate/tmp|/t[m]p/claude|scratch[p]ad)")
CLAUDE_REL = re.compile(r"(?<![\w/~.-])\.claude/[A-Za-z0-9_./-]+")
RR_ID = re.compile(r"\brr-[a-z0-9]+(?:-[a-z0-9]+)+")
TRANSCRIPT_PATH = re.compile(r"(^|/)results/transcripts/")
NEXTEST_RUN_ID = re.compile(r"^\s*Nextest run ID [0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-"
                            r"[0-9a-fA-F]{12} with nextest profile: [A-Za-z0-9_-]+$")
EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@([A-Za-z0-9.-]+\.[A-Za-z]{2,})")
RESERVED_DOMAIN = re.compile(r"(^|\.)(invalid|example|test|localhost)$|(^|\.)example\.(com|net|org)$", re.I)
COAUTHOR = re.compile(r"^\s*Co-Authored-By:", re.I)
HUNK = re.compile(rb"^@@+ (?:-\S+ )+\+(\d+)(?:,\d+)? @@+")
DISABLE = set()  # --test controls only


class InputError(Exception):
    pass


def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()


def sha256_file(path):
    with open(path, "rb") as f:
        return sha256_bytes(f.read())


GIT_HOOK_ENV = ("GIT_INDEX_FILE", "GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX")


def clean_env(extra=None):
    """os.environ without the variables git exports to a hook (they would point every git call at the
    committer's index and repository), plus `extra`. Every pathspec is literal: a file name is passed after `--`,
    and a name like `:(glob)x` or `:(exclude)*` read as magic gives another file's diff or none. No call here
    uses a glob or magic pathspec."""
    e = {k: v for k, v in os.environ.items() if k not in GIT_HOOK_ENV}
    e["LC_ALL"] = "C"
    if "literal-pathspec" not in DISABLE:
        e["GIT_LITERAL_PATHSPECS"] = "1"
    e.update(extra or {})
    return e


def git(repo, *args, env=None):
    r = subprocess.run(["git", "-C", repo, "--no-pager"] + list(args), capture_output=True, env=clean_env(env))
    if r.returncode != 0:
        raise InputError("git %s: %s" % (" ".join(args), r.stderr.decode(errors="replace").strip()))
    return r.stdout


def git_config(repo, key):
    if not repo:
        return ""
    r = subprocess.run(["git", "-C", repo, "config", "--get", key], capture_output=True, env=clean_env())
    return r.stdout.decode(errors="replace").strip() if r.returncode == 0 else ""


# ---------------------------------------------------------------- classes

def read_tsv(path, source):
    with open(path, "rb") as f:
        data = f.read()
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as e:
        raise InputError("%s is not valid UTF-8 (byte %d)" % (source, e.start))
    out = []
    for n, raw in enumerate(text.splitlines(), 1):
        if not raw.strip() or raw.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) not in (2, 3) or not parts[0] or not parts[1]:
            raise InputError("%s line %d is not `name<TAB>regex<TAB>rule`" % (source, n))
        out.append((parts[0], parts[1], parts[2] if len(parts) == 3 else "", source))
    return out


def private_list_path():
    return os.environ.get("PROXENOS_DISCLOSURE_PATTERNS") or os.path.expanduser(
        "~/.config/proxenos/disclosure-patterns.tsv")


def load_classes(classes_path, config_repo):
    """(classes, header lines). Raises InputError for every exit-2 case."""
    if not os.path.isfile(classes_path):
        raise InputError("no class file")
    classes = read_tsv(classes_path, "the class file")
    if not classes:
        raise InputError("the class file holds no class")
    header = ["classes: %s sha256 %s, %d classes" % (os.path.basename(classes_path), sha256_file(classes_path),
                                                      len(classes))]
    required = git_config(config_repo, "proxenos.privatePatterns") == "required"
    want = git_config(config_repo, "proxenos.privatePatterns.sha256")
    p = private_list_path()
    present = os.path.isfile(p) and os.path.getsize(p) > 0
    if not present:
        if required and "required-list" not in DISABLE:
            raise InputError("the private list is required on this clone (git config proxenos.privatePatterns) "
                             "and is missing or empty")
        header.append("NOTICE: no private list: the generic classes ran")
        return classes, header
    got = sha256_file(p)
    if want and got != want:
        raise InputError("the private list's sha256 is not the one git config proxenos.privatePatterns.sha256 names")
    private = read_tsv(p, "the private list")
    if not private and required:
        raise InputError("the private list is required on this clone and holds no class")
    tracked = set(c[0] for c in classes)
    clash = sorted(c[0] for c in private if c[0] in tracked)
    if clash and "name-clash" not in DISABLE:
        raise InputError("a private class takes a tracked class's name: %s" % ", ".join(clash))
    header.append("private list: sha256 %s, %d classes%s" % (got, len(private), " (required)" if required else ""))
    return classes + private, header


def check_patterns(classes):
    for name, pat, _, _ in classes:
        r = subprocess.run([GREP, "-E", pat], input=b"", capture_output=True, env={"LC_ALL": "C"})
        if r.returncode == 2:
            raise InputError("class %s: grep refuses its pattern" % name)


# ---------------------------------------------------------------- targets
# A target is (kind, place-of-target, [(place, full line bytes)]); kind is msg | text | added | paths | blob.

def header_path(line):
    """The new path a `diff --git` header names, or None when it cannot be read without guessing: git leaves a
    name with spaces unquoted, so `a/X b/Y` splits only where both halves are the same name, and a quoted pair is
    unquoted."""
    rest = line[len(b"diff --git "):]
    if rest.startswith(b'"') or rest.endswith(b'"'):
        parts, cur, inq, i = [], b"", False, 0
        while i < len(rest):
            ch = rest[i:i + 1]
            if ch == b'"' and (len(cur) - len(cur.rstrip(b"\\"))) % 2 == 0:
                inq = not inq
                cur += ch
            elif ch == b" " and not inq:
                parts.append(cur)
                cur = b""
            else:
                cur += ch
            i += 1
        parts.append(cur)
        if len(parts) != 2:
            return None
        new = gitpath.c_unquote(parts[1])
        return new[2:] if new.startswith(b"b/") else None
    if rest.count(b" b/") == 1:
        return rest.split(b" b/", 1)[1]
    half = (len(rest) - 5) // 2
    if half > 0 and rest == b"a/" + rest[2:2 + half] + b" b/" + rest[2:2 + half]:
        return rest[2:2 + half]
    return None


def hunk_lines(diff, path):
    """Added lines of ONE file's diff as (path, new line number, bytes); the path is the caller's."""
    added, in_hunk, n = [], False, 0
    for line in diff.split(b"\n"):
        if line.startswith(b"@@"):
            in_hunk = True
            m = HUNK.match(line)
            n = int(m.group(1)) if m else 0
            continue
        if not in_hunk:
            continue
        if line.startswith(b"+"):
            added.append((path, n, line[1:]))
            n += 1
        elif line.startswith(b" "):
            n += 1
        elif line[:1] in (b"-", b"\\"):
            continue
        else:
            in_hunk = False
    return added


def parse_patch(data):
    """--patch: added lines, added/renamed path names and binary entries of a patch file. A header whose path
    cannot be read without guessing is an input error (exit 2), never a guess."""
    added, paths, binaries = [], [], []
    sections, cur = [], None
    for line in data.split(b"\n"):
        if line.startswith(b"diff --git "):
            hp = header_path(line)
            if hp is None and "header-guess" not in DISABLE:
                raise InputError("a diff header names its path ambiguously; scan with --staged or --commit")
            if hp is None:
                hp = line.rsplit(b" b/", 1)[-1]
            cur = [hp, []]
            sections.append(cur)
        elif cur is not None:
            cur[1].append(line)
    for hp, body in sections:
        path = hp.decode("utf-8", "surrogateescape")
        head = []
        for line in body:
            if line.startswith(b"@@"):
                break
            head.append(line)
        if any(l.startswith(b"new file mode") for l in head) or any(l.startswith((b"rename to ", b"copy to "))
                                                                      for l in head):
            paths.append(hp)
        if any(l.startswith(b"Binary files ") or l == b"GIT binary patch" for l in head):
            binaries.append(hp)
        added += hunk_lines(b"\n".join(body), path)
    return added, paths, binaries


def name_status(repo, revs, env=None):
    """[(status letter, old path, new path)] from `git diff -z --name-status -M -C <revs>`."""
    raw = git(repo, *(["diff", "--no-color", "-M", "-C", "--name-status", "-z"] + revs), env=env).split(b"\0")
    out, i = [], 0
    while i < len(raw) and raw[i]:
        st = raw[i][:1]
        if st in (b"R", b"C"):
            out.append((st, raw[i + 1], raw[i + 2]))
            i += 3
        else:
            out.append((st, raw[i + 1], raw[i + 1]))
            i += 2
    return out


def file_diffs(repo, revs, env=None):
    """(added lines, new path names, binary paths) by reading each changed file's own diff, named by its
    name-status entry: a path is never parsed out of a diff header. An entry whose diff holds more than one file,
    or none, is an input error."""
    added, paths, binaries = [], [], []
    for st, old, new in name_status(repo, revs, env):
        if st == b"D":
            continue
        # A copy's source is still in the tree and may be modified in the same change (that is when -C finds it):
        # naming both paths would give the source's own diff too. The copy alone reads as an added file, every
        # line scanned. A rename's source is gone, so naming both gives the one rename entry.
        spec = [old.decode("utf-8", "surrogateescape"), new.decode("utf-8", "surrogateescape")] \
            if old != new and st == b"R" else [new.decode("utf-8", "surrogateescape")]
        d = git(repo, *(["diff", "--no-color", "--no-ext-diff", "--no-textconv", "-M", "-C", "--unified=0"] + revs +
                        ["--"] + spec), env=env)
        headers = sum(1 for l in d.split(b"\n") if l.startswith(b"diff --git "))
        if headers > 1:
            raise InputError("one file's diff holds more than one file")
        if headers == 0 and "no-header" not in DISABLE:
            raise InputError("a changed file's own diff names no file: its lines were not read")
        if st in (b"A", b"R", b"C"):
            paths.append(new)
        ns = git(repo, *(["diff", "--no-color", "-M", "-C", "--numstat", "-z"] + revs + ["--"] + spec), env=env)
        if ns.startswith(b"-\t-\t"):
            binaries.append(new)
        added += hunk_lines(d, new.decode("utf-8", "surrogateescape"))
    return added, paths, binaries


def merge_added(repo, full, parents):
    """Lines git's combined diff marks added against every parent, file by file (a path is never parsed out of a
    header): only a file that differs from every parent can hold one."""
    n = len(parents)
    sets = [set(git(repo, "diff", "--name-only", "-z", "--no-renames", p, full).split(b"\0")) - {b""}
            for p in parents]
    added = []
    for path in sorted(set.intersection(*sets)):
        p = path.decode("utf-8", "surrogateescape")
        cc = git(repo, "show", "--cc", "--format=", "--no-color", "--no-ext-diff", "--no-textconv", "--unified=0",
                 full, "--", p)
        in_hunk, ln = False, 0
        for line in cc.split(b"\n"):
            if line.startswith(b"@" * (n + 1)):
                in_hunk = True
                m = HUNK.match(line)
                ln = int(m.group(1)) if m else 0
                continue
            if not in_hunk:
                continue
            if len(line) >= n and line[:n] == b"+" * n:
                added.append((p, ln, line[n:]))
            if b"-" not in line[:n]:
                ln += 1
    return added


def lines_of(data):
    parts = data.split(b"\n")
    if parts and parts[-1] == b"":
        parts.pop()
    return parts


def commit_targets(repo, sha):
    full = git(repo, "rev-parse", "--verify", sha + "^{commit}").decode().strip()
    parents = git(repo, "rev-list", "--parents", "-n", "1", full).decode().split()[1:]
    msg = git(repo, "log", "-1", "--format=%B", full)
    if len(parents) > 1:
        added = merge_added(repo, full, parents)
        sides = [file_diffs(repo, [p, full]) for p in parents]
        paths = [x for x in sides[0][1] if all(x in s[1] for s in sides[1:])]
        binaries = [x for x in sides[0][2] if all(x in s[2] for s in sides[1:])]
    else:
        added, paths, binaries = file_diffs(repo, [parents[0] if parents else EMPTY_TREE, full])
    mplace = "message of %s" % full
    at, exempt = added_target(added)
    targets = [("msg", mplace, [("%s line %d" % (mplace, i), l) for i, l in enumerate(lines_of(msg), 1)]), at,
               ("paths", "path names", [(p.decode("utf-8", "replace") + " (path name)", p) for p in paths])]
    for b in binaries:
        p = b.decode("utf-8", "surrogateescape")
        if p == SELF_EXEMPT and "self-exempt" not in DISABLE:
            continue
        targets.append(("blob", p, git(repo, "cat-file", "blob", "%s:%s" % (full, p))))
    return "commit %s" % full, targets, exempt


def staged_targets(repo, index_file):
    """The index against HEAD (or the empty tree before a first commit): added lines, path names and the binary
    blobs it stages, each file by its name-status entry; index_file is the index git commit is building."""
    env = {"GIT_INDEX_FILE": index_file} if index_file else None
    head = subprocess.run(["git", "-C", repo, "rev-parse", "-q", "--verify", "HEAD^{commit}"], capture_output=True,
                          env=clean_env(env)).stdout.decode().strip() or EMPTY_TREE
    added, paths, binaries = file_diffs(repo, ["--cached", head], env)
    at, exempt = added_target(added)
    targets = [at, ("paths", "path names", [(p.decode("utf-8", "replace") + " (path name)", p) for p in paths])]
    for b in binaries:
        p = b.decode("utf-8", "surrogateescape")
        if p == SELF_EXEMPT and "self-exempt" not in DISABLE:
            continue
        targets.append(("blob", p, git(repo, "cat-file", "blob", ":" + p, env=env)))
    return "staged index against %s" % head, targets, exempt


def added_target(added):
    """(target, the number of added lines exempt by path)."""
    rows, exempt = [], 0
    for path, n, l in added:
        if path == SELF_EXEMPT and "self-exempt" not in DISABLE:
            exempt += 1
            continue
        rows.append(("%s:%d" % (path, n), l))
    return ("added", "added lines", rows), exempt


def utf16_codec(data):
    if data.startswith(b"\xff\xfe") or data.startswith(b"\xfe\xff"):
        return "utf-16"
    sample = data[:4096]
    if len(sample) < 2 or ("utf16-short" in DISABLE and len(sample) < 64):
        return None
    odd = sample[1::2].count(0) / max(1, len(sample[1::2]))
    even = sample[0::2].count(0) / max(1, len(sample[0::2]))
    if odd > 0.4 and even < 0.1:
        return "utf-16-le"
    if even > 0.4 and odd < 0.1:
        return "utf-16-be"
    return None


def grep_numbers(data, pattern, binary=True):
    """Line numbers grep matches. Always -a: the targets are lines this script split itself, and grep without it
    prints only "Binary file matches" for input with a NUL byte anywhere in its first buffer."""
    args = [GREP, "-a", "-n", "-E", pattern] if binary or "grep-a" not in DISABLE else [GREP, "-n", "-E", pattern]
    r = subprocess.run(args, input=data, capture_output=True, env={"LC_ALL": "C"})
    if r.returncode == 2:
        raise InputError("grep failed on a pattern")
    out = []
    for line in r.stdout.split(b"\n"):
        if line and line[:1].isdigit():
            out.append(int(line.partition(b":")[0]))
    return out


# ---------------------------------------------------------------- rules

def ledger_texts(tree):
    files = [os.path.join(tree, "docs/decisions/rulings.md")]
    pend = os.path.join(tree, "docs/decisions/pending")
    if os.path.isdir(pend):
        files += [os.path.join(pend, f) for f in sorted(os.listdir(pend)) if f.endswith(".md")]
    out = []
    for f in files:
        try:
            with open(f, encoding="utf-8", errors="replace") as fh:
                out.append(fh.read())
        except OSError:
            pass
    return out


def has_row(tree, rid, cache):
    if "ledger" not in cache:
        cache["ledger"] = ledger_texts(tree)
    row = re.compile(r"^\|\s*" + re.escape(rid) + r"\s*\|", re.M)
    return any(row.search(t) for t in cache["ledger"])


def tracked(tree, rel):
    return os.path.exists(os.path.join(tree, rel)) and subprocess.run(
        ["git", "-C", tree, "ls-files", "--error-unmatch", "--", rel], capture_output=True,
        env=clean_env()).returncode == 0


def judge_line(rule, kind, path, text, ctx):
    """-> (verdict ok|judge|stop, real bool, why with detail, why fit for public mode). path: the repository path
    the line belongs to (its key), or the message or text's own name."""
    in_transcript = kind == "added" and bool(TRANSCRIPT_PATH.search(path))
    if rule == "ruling-row":
        ids = RR_ID.findall(text)
        missing = [i for i in ids if not has_row(ctx["tree"], i, ctx["cache"])]
        if not missing:
            return "ok", False, "row found for " + ", ".join(ids), "each id has its ledger row"
        return "stop", False, "no ledger row for " + ", ".join(missing), "an id with no ledger row"
    if rule == "nextest-transcript":
        if in_transcript and NEXTEST_RUN_ID.match(text):
            return "ok", False, "the nextest run id line in a transcript", "the nextest run id line in a transcript"
        if "uuid-listed" in DISABLE:
            return "stop", True, "a uuid outside the ruled nextest line", "a uuid outside the ruled nextest line"
        return "judge", False, "a uuid outside the ruled nextest line: listed, never a real hit", \
            "a uuid outside the ruled nextest line"
    if rule == "tracked-path":
        if HOME_OR_SCRATCH.search(text):
            return "stop", True, "a home or scratch path", "a home or scratch path"
        if in_transcript and "~/" in text:
            return "judge", False, ("a ~/ path in a copied transcript: does the folder README name the file, the "
                                    "lines and both hashes?"), "a ~/ path in a copied transcript"
        toks = [re.sub(r":\d+(-\d+)?$", "", t.rstrip(".,:;)`'\"")) for t in CLAUDE_REL.findall(text)]
        if toks and ("mixed-path" in DISABLE or len(toks) == text.count(".claude/")) and \
                all(tracked(ctx["tree"], t) for t in toks):
            return "ok", False, "a tracked repository-relative .claude/ path", "a tracked .claude/ path"
        return "stop", False, "a .claude/ path that is not tracked, or not repository-relative", \
            "an untracked .claude/ path"
    if rule == "address-lane":
        if not ctx["address_ok"]:
            return "stop", True, "an address the address check did not pass", "an address the address check refused"
        if ctx["denylist"]:
            return "ok", False, "the address check passed with a denylist", "address check passed with a denylist"
        if ctx["denylist_required"]:
            return "stop", False, "no address denylist on a clone that requires one", "no denylist where required"
        return "judge", False, "the address check passed with no denylist: a public address is unchecked", \
            "address check passed, no denylist"
    if rule == "noreply":
        hosts = EMAIL.findall(text)
        whole = [m.group(0) for m in EMAIL.finditer(text)]
        good = hosts and all((a == "noreply@anthropic.com" and COAUTHOR.match(text)) or
                             (RESERVED_DOMAIN.search(h) and "reserved" not in DISABLE)
                             for a, h in zip(whole, hosts))
        if good:
            return "ok", False, "the Co-Authored-By noreply address or a reserved name", \
                "noreply trailer or reserved name"
        return "stop", False, "an address other than the noreply trailer or a reserved name", \
            "an address that is not reserved"
    if rule == "role-word":
        return "judge", False, "a role word, not the operator's words quoted?", "a role word"
    if rule == "judge":
        return "judge", False, "the reader rules", "the reader rules"
    if rule == "desk-id":
        return "stop", True, "a desk id", "a desk id"
    if rule == "secret":
        return "stop", "secret-real" not in DISABLE, "a secret's form", "a secret's form"
    if rule == "change-text-stop":
        if kind in ("msg", "text"):
            return "stop", False, "infrastructure state in a change text", "infrastructure state in a change text"
        return "ok", False, "read in change texts only", "read in change texts only"
    if rule == "stop":
        return "stop", False, "a stop class", "a stop class"
    return "stop", False, "a class with no rule (%s)" % (rule or "empty"), "a class with no rule"


# ---------------------------------------------------------------- scan

def show(b):
    s = b.decode("latin-1")
    s = "".join(c if (c == "\t" or 32 <= ord(c) < 127 or ord(c) >= 160) else "\\x%02x" % ord(c) for c in s)
    if len(s) > MAX_SHOWN:
        s = s[:MAX_SHOWN] + " ...[line continues: %d more chars]" % (len(s) - MAX_SHOWN)
    return s


def scan(classes, targets, ctx):
    """-> (counts, matches): matches are dicts, one per (class, matching line)."""
    counts, matches = [], []
    for tlabel, (kind, tplace, rows) in targets:
        if kind == "blob":
            data = rows
            variants = [(tplace, data, True)]
            codec = utf16_codec(data)
            if codec and "utf16" not in DISABLE:
                variants.append(("%s (decoded %s)" % (tplace, codec),
                                 data.decode(codec, errors="replace").encode("utf-8"), True))
            for vplace, vdata, binary in variants:
                vlines = vdata.split(b"\n")
                for name, pat, rule, _ in classes:
                    nums = grep_numbers(vdata, pat, binary)
                    counts.append((name, "%s %s" % (tlabel, vplace), len(nums)))
                    for n in nums:
                        text = vlines[n - 1] if n <= len(vlines) else b""
                        matches.append(match_entry(name, rule, kind, "%s (binary) line %d" % (vplace, n), tplace,
                                                   text, ctx))
            continue
        data = b"".join(l + b"\n" for _, l in rows)
        binary = "grep-a" not in DISABLE or b"\0" in data[:8000]
        for name, pat, rule, _ in classes:
            nums = grep_numbers(data, pat, binary)
            counts.append((name, "%s %s" % (tlabel, tplace), len(nums)))
            for n in nums:
                place, text = rows[n - 1]
                # the key is what an answered-stop line names: the message or text, else the repository path
                key = tplace if kind in ("msg", "text") else place.rsplit(":", 1)[0] if kind == "added" else \
                    place[:-len(" (path name)")]
                matches.append(match_entry(name, rule, kind, place, key, text, ctx))
    return counts, matches


def match_entry(name, rule, kind, place, key, text, ctx):
    full = text.decode("utf-8", "replace").rstrip("\r")
    verdict, real, why, why_public = judge_line(rule, kind, key, full, ctx)
    return {"class": name, "rule": rule or "(none)", "kind": kind, "verdict": verdict, "real": real,
            "place": place, "key": key,
            "hash": sha256_bytes(text), "why": why, "why_public": why_public, "shown": show(text)}


def build_targets(a):
    targets, inputs, units, exempt = [], [], 0, 0
    commits = list(a.commit or [])
    for r in a.range or []:
        if ".." not in r:
            raise InputError("--range needs BASE..TIP")
        base, tip = r.split("..", 1)
        cs = git(a.repo, "rev-list", "--reverse", "%s..%s" % (base, tip)).decode().split()
        inputs.append("range %s..%s: %d commit(s)" % (git(a.repo, "rev-parse", base).decode().strip(),
                                                       git(a.repo, "rev-parse", tip).decode().strip(), len(cs)))
        commits += cs
    for c in commits:
        label, ts, ex = commit_targets(a.repo, c)
        inputs.append(label)
        exempt += ex
        units += ex
        for t in ts:
            targets.append((label.split()[1][:12], t))
            units += len(t[2]) if t[0] != "blob" else 1
    if a.staged:
        label, ts, ex = staged_targets(a.repo, os.path.abspath(a.index_file) if a.index_file else None)
        inputs.append(label)
        exempt += ex
        units += ex
        for t in ts:
            targets.append(("staged", t))
            units += len(t[2]) if t[0] != "blob" else 1
    for p in a.patch or []:
        with open(p, "rb") as f:
            data = f.read()
        added, paths, binaries = parse_patch(data)
        inputs.append("patch %s sha256 %s (binary hunks counted, not scannable: %d)" % (
            os.path.basename(p), sha256_bytes(data), len(binaries)))
        tl = os.path.basename(p)
        t1, ex = added_target(added)
        t2 = ("paths", "path names", [(x.decode("utf-8", "replace") + " (path name)", x) for x in paths])
        targets += [(tl, t1), (tl, t2)]
        exempt += ex
        units += len(t1[2]) + len(t2[2]) + ex
    for kind, files in (("msg", a.message or []), ("text", a.file or [])):
        for p in files:
            with open(p, "rb") as f:
                data = f.read()
            place = "message" if kind == "msg" else os.path.basename(p)
            inputs.append("%s %s sha256 %s" % ("message" if kind == "msg" else "file", os.path.basename(p),
                                                sha256_bytes(data)))
            rows = [("%s line %d" % (place, i), l) for i, l in enumerate(lines_of(data), 1)]
            targets.append((place, (kind, place, rows)))
            units += len(data)
    if not targets and not commits and not a.staged:
        raise InputError("no target: give --commit, --range, --staged, --patch, --message or --file")
    if units == 0 and "empty-input" not in DISABLE:
        raise InputError("nothing was scanned: the targets hold no added line, no message byte and no path name")
    return targets, inputs, exempt


def place_path(m):
    """The repository path in a match's place, or None for a message or a text."""
    if m["kind"] in ("msg", "text"):
        return None
    return m["key"]


def path_matches(path, classes, cache):
    """Whether any class matches the path itself (its name then IS matched text)."""
    if path not in cache:
        args = [GREP, "-a", "-q", "-E"] + [x for _, pat, _, _ in classes for x in ("-e", pat)]
        cache[path] = subprocess.run(args, input=path.encode("utf-8", "surrogateescape") + b"\n",
                                     capture_output=True, env={"LC_ALL": "C"}).returncode == 0
    return cache[path]


def public_place(m, classes, cache):
    """(place, key) as public mode prints them: a path a class matches is shown by its hash, never by name."""
    path = place_path(m)
    if path is None or "public-path" in DISABLE or not path_matches(path, classes, cache):
        return m["place"], m["key"]
    h = sha256_bytes(path.encode("utf-8", "surrogateescape"))
    return m["place"].replace(path, "<path sha256 %s>" % h[:12]), "path-sha256:" + h


def render(header, inputs, counts, matches, public, exempt, classes=()):
    out = ["# check-disclosure report%s" % (" (public mode: no matched text)" if public else "")]
    out += ["# " + h for h in header]
    out += ["# input: " + i for i in inputs]
    if exempt:
        out.append("# exempt by name: %s (%d added lines not scanned)" % (SELF_EXEMPT, exempt))
    out.append("")
    tally = {"ok": 0, "judge": 0, "stop": 0}
    for m in matches:
        tally[m["verdict"]] += 1
    real = sum(1 for m in matches if m["real"])
    out.append("SUMMARY: matched %d: ruled %d, judge %d, stop %d (real hits %d)" % (
        len(matches), tally["ok"], tally["judge"], tally["stop"], real))
    out.append("")
    out.append("## Counts (matching lines, per class per target)")
    for name, label, n in counts:
        if n:
            out.append("%s\t%s\t%d" % (name, label, n))
    out.append("")
    out.append("## Matches: M <verdict> <real|advisory|-> <class> <rule> <hash12> <place> | <why>%s" % (
        "" if public else " | <line>"))
    cache = {}
    for m in matches:
        if public:
            m["place"], m["key"] = public_place(m, classes, cache)
    for m in matches:
        mark = "real" if m["real"] else ("advisory" if m["verdict"] != "ok" else "-")
        line = "M %s %s %s %s %s %s | %s" % (m["verdict"], mark, m["class"], m["rule"], m["hash"][:12], m["place"],
                                             m["why_public"] if public else m["why"])
        if not public or "public-mode" in DISABLE:
            line += " | " + m["shown"]
        out.append(line)
    out.append("")
    out.append("## Keys: K <verdict> <class> <full sha256> <key> (the answered-stop match: class, place, hash)")
    for m in matches:
        if m["verdict"] != "ok":
            out.append("K %s %s %s %s" % (m["verdict"], m["class"], m["hash"], m["key"]))
    return "\n".join(out) + "\n", tally, real


def denylist_present():
    p = os.environ.get("PROXENOS_ADDRESS_DENYLIST") or os.path.expanduser("~/.config/proxenos/address-denylist")
    return os.path.isfile(p)


def run_scan(a):
    public = bool(a.public or os.environ.get("CI"))
    classes, header = load_classes(a.classes, a.config_repo or a.repo)
    check_patterns(classes)
    targets, inputs, exempt = build_targets(a)
    ctx = {"tree": os.path.abspath(a.tree or a.repo), "cache": {}, "address_ok": a.address_ok,
           "denylist": denylist_present(),
           "denylist_required": git_config(a.config_repo or a.repo, "proxenos.addressDenylist") == "required"}
    if public:
        header.append("public mode: CI never has a private list; the generic classes ran")
    counts, matches = scan(classes, targets, ctx)
    return render(header, inputs, counts, matches, public, exempt, classes)


def main_scan(a):
    if os.path.exists(a.out):
        raise InputError("--out exists; this script never overwrites")
    body, tally, real = run_scan(a)
    with open(a.out, "w") as f:
        f.write(body)
    print("check-disclosure: report %s sha256 %s" % (a.out if not (a.public or os.environ.get("CI")) else
                                                      os.path.basename(a.out), sha256_file(a.out)))
    print("check-disclosure: matched %d: ruled %d, judge %d, stop %d (real hits %d)" % (
        sum(tally.values()), tally["ok"], tally["judge"], tally["stop"], real))
    return 1 if tally["judge"] or tally["stop"] else 0


# ---------------------------------------------------------------- --test

TEST_CLASSES = (
    "P1-rr-id\t\\brr-[a-z0-9]+(-[a-z0-9]+)+\truling-row\n"
    "P2-uuid\t[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\tnextest-transcript\n"
    "P4-path\t(/U[s]ers/|/h[o]me/|scratch[p]ad|\\.claude/)\ttracked-path\n"
    "P5-addr\t(\\b10\\.[0-9]{1,3}\\.[0-9]{1,3}\\.[0-9]{1,3}\\b|\\b192\\.168\\.)\taddress-lane\n"
    "P6-email\t[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}\tnoreply\n"
    "P8-operator\t([Oo]perator)\trole-word\n"
    "P9-secret\t(s[k]-ant-[A-Za-z0-9_-]{20}|gh[p]_[A-Za-z0-9]{20})\tsecret\n"
    "P10-desk-id\t\\barb-[0-9]+\tdesk-id\n"
    "P11-infra\t[Ff]irewall\tchange-text-stop\n"
    "PX-unruled\tzebrafish\t\n"
)


# Fixture literals are assembled at run time, so this file holds none its own classes match.
RR, DESK, CL, HOME = "rr" + "-", "arb" + "-", "." + "claude/", "/" + "Users/someone/x"


def self_test():
    tmp = tempfile.mkdtemp(prefix="check-disclosure-test-")
    results = []
    me = os.path.abspath(__file__)
    try:
        repo = os.path.join(tmp, "repo")
        env = dict(os.environ, GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1", LC_ALL="C",
                   GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t.invalid", GIT_COMMITTER_NAME="t",
                   GIT_COMMITTER_EMAIL="t@t.invalid", GIT_AUTHOR_DATE="2026-01-01T00:00:00Z",
                   GIT_COMMITTER_DATE="2026-01-01T00:00:00Z")
        for k in ("PROXENOS_DISCLOSURE_PATTERNS", "PROXENOS_ADDRESS_DENYLIST", "CI"):
            env.pop(k, None)
        env["HOME"] = os.path.join(tmp, "home")
        os.makedirs(env["HOME"])

        def g(*a):
            r = subprocess.run(["git", "-C", repo] + list(a), env=env, capture_output=True)
            if r.returncode != 0:
                raise RuntimeError("git %s: %s" % (a, r.stderr.decode(errors="replace")))
            return r.stdout.decode().strip()

        def write(rel, data):
            p = os.path.join(repo, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(data)

        os.makedirs(repo)
        g("init", "-q", "-b", "main")
        g("config", "commit.gpgsign", "false")
        g("config", "core.hooksPath", os.path.join(tmp, "no-hooks"))
        write("docs/decisions/rulings.md", ("| Id | Date | Decision |\n|---|---|---|\n| " + RR +
                                            "has-row-1 | x | y |\n").encode())
        write(CL + "rules/kept.md", b"kept\n")
        write("notes.txt", b"plain\n")
        write("old-name.txt", b"moved content\n")
        g("add", "-A")
        g("commit", "-q", "-m", "base")
        base = g("rev-parse", "HEAD")
        classes = os.path.join(tmp, "classes.tsv")
        with open(classes, "w") as f:
            f.write(TEST_CLASSES)
        n = [0]

        def run(args, extra_env=None):
            n[0] += 1
            out = os.path.join(tmp, "out-%d.txt" % n[0])
            e = dict(env, **(extra_env or {}))
            if DISABLE:
                # a control: run in-process so the disabled mechanism takes effect
                ns = parser().parse_args(["--repo", repo, "--classes", classes, "--out", out] + args)
                saved = dict(os.environ)
                os.environ.clear()
                os.environ.update(e)
                try:
                    try:
                        with contextlib.redirect_stdout(io.StringIO()):
                            rc = main_scan(ns)
                    except InputError:
                        rc = 2
                    except Exception:  # a crash: exit 1, as the subprocess form reports it
                        rc = 1
                finally:
                    os.environ.clear()
                    os.environ.update(saved)
                body = open(out).read() if os.path.exists(out) else ""
                return rc, body, ""
            r = subprocess.run([sys.executable, "-I", me, "--repo", repo, "--classes", classes, "--out", out] + args,
                               env=e, capture_output=True)
            body = open(out).read() if os.path.exists(out) else ""
            return r.returncode, body, (r.stdout + r.stderr).decode(errors="replace")

        def m_lines(body, cls):
            return [l for l in body.splitlines() if l.startswith("M ") and l.split()[3] == cls]

        def case(name, cond):
            results.append((name, bool(cond)))

        uuid = "123e4567" + "-e89b-12d3-a456-426614174000"
        nx = "Nextest run ID %s with nextest profile: default" % uuid
        dirty = (RR + "has-row-1 is ruled\n" + RR + "no-row-1 is not\n"
                 "see " + CL + "rules/kept.md and " + CL + "rules/absent.md\n"
                 "ran in " + HOME + "\n"
                 "the desk said " + DESK + "12\n"
                 "the operator said so\n"
                 "mail t@t.invalid\nmail a@corp-mail.co\n"
                 "zebrafish\n"
                 "the Firewall rule\n")
        write("notes.txt", b"plain\n" + dirty.encode())
        write("docs/prds/x/results/transcripts/T0/run.log", (nx + "\nsession " + uuid + "\nin ~/w/" + CL + "x\n").encode())
        write(SELF_EXEMPT, ("P9\tsk" + "-ant-\tstop\n" + RR + "in-the-class-file-1\n").encode())
        g("mv", "old-name.txt", "scratch" + "pad-notes.txt")
        write("img.bin", b"\x00\x01PNG\x00 " + (DESK + "77").encode() + b" \x00\xff\n")
        write("ps.log", ("\ufeffPS> echo " + DESK + "78\r\nok\r\n").encode("utf-16-le") * 8)
        g("add", "-A")
        g("commit", "-q", "-m", "dirty\n\nper " + RR + "no-row-2, the firewall is fine\n")
        dirty_c = g("rev-parse", "HEAD")
        # a side branch brings a desk id; merged, it is the side's line, not the merge's
        g("checkout", "-q", "-b", "side", base)
        write("side.txt", ("side says " + DESK + "90\n").encode())
        g("add", "-A")
        g("commit", "-q", "-m", "side")
        side = g("rev-parse", "HEAD")
        g("checkout", "-q", "-b", "m1", dirty_c)
        g("merge", "-q", "--no-ff", "--no-edit", "side")
        clean_merge = g("rev-parse", "HEAD")
        g("checkout", "-q", "-b", "side2", base)
        write("side2.txt", b"side two\n")
        g("add", "-A")
        g("commit", "-q", "-m", "side two")
        g("checkout", "-q", "m1")
        g("merge", "-q", "--no-ff", "--no-commit", "side2")
        write("side2.txt", ("side two\nthe merge writes " + DESK + "91\n+ a merge line " + DESK + "92\n").encode())
        g("add", "-A")
        g("commit", "-q", "--no-edit")
        own_merge = g("rev-parse", "HEAD")
        g("checkout", "-q", "-b", "u1", base)
        write("docs/u.md", ("doc " + uuid + "\n").encode())
        write("crates/x/src/lib.rs", ("// fixture " + uuid + "\n").encode())
        write("cfg.txt", ("key sk" + "-ant-api03-" + "x" * 20 + "\n").encode())
        g("add", "-A")
        g("commit", "-q", "-m", "u\n\nsession " + uuid + "\n")
        uc = g("rev-parse", "HEAD")
        g("checkout", "-q", "-b", "p1", base)
        sec = "sk" + "-ant-api03-" + "x" * 20
        write("docs/x b/" + SELF_EXEMPT, (HOME + "\n" + sec + "\n").encode())
        write("docs/y b/crates/z.md", ("id " + uuid + "\n").encode())
        write("docs/" + "scratch" + "pad-\u00e9.md", ("plain\n" + DESK + "31\n").encode())
        write("docs/a b.md", b"one\n")
        write("docs/nul.txt", b"x" * 9000 + b"\n\x00 here\n" + (DESK + "32\n").encode())
        write("short16.bin", ("sk" + "-ant-" + "x" * 20).encode("utf-16-le"))
        write("notes-10." + "1.2.3.txt", b"plain\n")
        g("add", "-A")
        g("commit", "-q", "-m", "paths")
        pc = g("rev-parse", "HEAD")
        g("mv", "docs/a b.md", "docs/c b.md")
        write("docs/c b.md", ("one\n" + DESK + "33\n").encode())
        g("add", "-A")
        g("commit", "-q", "-m", "rename")
        rc_ = g("rev-parse", "HEAD")
        g("checkout", "-q", "main")

        def cases():
            rc, body, _ = run(["--commit", base])
            case("T1 a clean commit: exit 0, no stop and no JUDGE line", rc == 0 and "judge 0, stop 0" in body)
            rc, body, _ = run(["--commit", dirty_c])
            p1 = m_lines(body, "P1-rr-id")
            case("T2 ruling-row: a row is ruled, a missing row is a stop",
                 any(l.startswith("M ok") for l in p1) and any(l.startswith("M stop") for l in p1))
            p4 = m_lines(body, "P4-path")
            case("T3 tracked-path: a home path is a real stop", any(l.startswith("M stop real") and
                                                                    "notes.txt:" in l for l in p4))
            case("T3b tracked-path: an untracked .claude/ path is an advisory stop",
                 any("M stop advisory" in l and "absent.md" in l for l in p4))
            case("T3c tracked-path: a scratch path name is a real stop",
                 any("M stop real" in l and "(path name)" in l for l in p4))
            p2 = m_lines(body, "P2-uuid")
            case("T4 nextest-transcript: the nextest line in a transcript is ruled, another uuid is a JUDGE line",
                 any(l.startswith("M ok") for l in p2) and any(l.startswith("M judge advisory") for l in p2))
            case("T4b tracked-path: a ~/ path in a transcript is a JUDGE line",
                 any(l.startswith("M judge") and "transcripts" in l for l in p4))
            case("T5 desk-id: a real stop", any(l.startswith("M stop real") for l in m_lines(body, "P10-desk-id")))
            case("T6 role-word: a JUDGE line", any(l.startswith("M judge") for l in m_lines(body, "P8-operator")))
            p6 = m_lines(body, "P6-email")
            case("T7 noreply: a reserved name is ruled, another address is a stop",
                 any(l.startswith("M ok") and "t@t.invalid" in l for l in p6) and
                 any(l.startswith("M stop") and "corp-mail" in l for l in p6))
            case("T8 an unruled class is a stop", any(l.startswith("M stop") for l in m_lines(body, "PX-unruled")))
            p11 = m_lines(body, "P11-infra")
            case("T9 change-text-stop: a stop in the message, ruled in added lines",
                 any(l.startswith("M stop") and "message of" in l for l in p11) and
                 any(l.startswith("M ok") and "notes.txt:" in l for l in p11))
            case("T10 the class file's own lines are exempt by path",
                 RR + "in-the-class-file-1" not in body and "exempt by name" in body)
            case("T11 a line's place is its path and new-file line", " notes.txt:4 | " in body)
            case("T12 exit 1 with stops", rc == 1)
            rc, body, _ = run(["--commit", dirty_c, "--public"])
            case("T14 public mode prints no matched line", HOME not in body and DESK + "12" not in body
                 and "a@corp-mail" not in body and "M stop real" in body)
            empty = os.path.join(tmp, "empty.patch")
            open(empty, "wb").close()
            rc, body, out = run(["--patch", empty])
            case("T15 an empty input is exit 2, nothing was scanned", rc == 2)
            priv = os.path.join(tmp, "private.tsv")
            with open(priv, "w") as f:
                f.write("P1-rr-id\tnothing\tstop\n")
            rc, _, _ = run(["--commit", base], {"PROXENOS_DISCLOSURE_PATTERNS": priv})
            case("T16 a private class that takes a tracked class's name is exit 2", rc == 2)
            g("config", "proxenos.privatePatterns", "required")
            rc, _, _ = run(["--commit", base], {"PROXENOS_DISCLOSURE_PATTERNS": os.path.join(tmp, "none.tsv")})
            case("T17 a missing REQUIRED private list is exit 2", rc == 2)
            with open(os.path.join(tmp, "not-utf8.tsv"), "wb") as f:
                f.write(b"PX-bad\t\xff\xfe\tstop\n")
            rc, _, err = run(["--commit", base], {"PROXENOS_DISCLOSURE_PATTERNS": os.path.join(tmp, "not-utf8.tsv")})
            case("T46 a private list that is not valid UTF-8 is exit 2, an input error naming the list",
                 rc == 2 and "the private list is not valid UTF-8" in err and "Traceback" not in err)
            with open(priv, "w") as f:
                f.write("PZ-host\tzebrafish\tjudge\n")
            rc, body, _ = run(["--commit", dirty_c], {"PROXENOS_DISCLOSURE_PATTERNS": priv})
            case("T18 a present private list is merged and named by hash, never by path",
                 "private list: sha256" in body and priv not in body and m_lines(body, "PZ-host"))
            g("config", "proxenos.privatePatterns.sha256", "0" * 64)
            rc, _, _ = run(["--commit", dirty_c], {"PROXENOS_DISCLOSURE_PATTERNS": priv})
            case("T19 a private list whose hash differs from the key's is exit 2", rc == 2)
            g("config", "--unset", "proxenos.privatePatterns.sha256")
            g("config", "--unset", "proxenos.privatePatterns")
            rc, body, _ = run(["--commit", base])
            case("T20 no private list and no key: a NOTICE line, not a block", rc == 0 and "NOTICE: no private list"
                 in body)
            rc, body, _ = run(["--range", "%s..%s" % (base, dirty_c)])
            case("T21 --range scans each commit in it", "input: commit %s" % dirty_c in body and
                 "input: commit %s" % base not in body)
            g("config", "proxenos.addressDenylist", "required")
            write("addr.txt", ("at 10." + "1.2.3\n").encode())
            g("add", "-A")
            g("commit", "-q", "-m", "addr")
            ac = g("rev-parse", "HEAD")
            rc, body, _ = run(["--commit", ac, "--address-ok"])
            case("T22 address-lane: no denylist where one is required is a stop",
                 any(l.startswith("M stop advisory") for l in m_lines(body, "P5-addr")))
            rc, body, _ = run(["--commit", ac])
            case("T23 address-lane: an address the check refused is a real stop",
                 any(l.startswith("M stop real") for l in m_lines(body, "P5-addr")))
            g("config", "--unset", "proxenos.addressDenylist")
            rc, body, _ = run(["--commit", ac, "--address-ok"])
            case("T24 address-lane: passed, no denylist, not required: a JUDGE line",
                 any(l.startswith("M judge") for l in m_lines(body, "P5-addr")))
            g("reset", "-q", "--hard", dirty_c)
            rc, body, _ = run(["--commit", dirty_c])
            p10 = m_lines(body, "P10-desk-id")
            case("T25 a binary blob is scanned with grep -a", any("img.bin (binary)" in l for l in p10))
            case("T26 a UTF-16 file is scanned decoded", any("ps.log (decoded" in l for l in p10))
            rc, body, _ = run(["--commit", clean_merge])
            case("T27 a clean merge: the side branch's line is not the merge's", not m_lines(body, "P10-desk-id"))
            rc, body, _ = run(["--commit", own_merge])
            case("T28 a merge's own lines are scanned, one that starts '+ ' too",
                 len(m_lines(body, "P10-desk-id")) == 2 and "side2.txt:3 " in body)
            rc, body, _ = run(["--commit", uc])
            p2 = m_lines(body, "P2-uuid")
            case("T29 a uuid is a JUDGE line, never a real hit: in a docs line, in the message and under crates/",
                 any("M judge advisory" in l and "docs/u.md:" in l for l in p2) and
                 any("M judge advisory" in l and "message of" in l for l in p2) and
                 any("M judge advisory" in l and "crates/x/src/lib.rs:" in l for l in p2))
            case("T30 secret: a secret's form is a real stop",
                 any(l.startswith("M stop real") and "cfg.txt:" in l for l in m_lines(body, "P9-secret")))
            rc, body, _ = run(["--commit", pc])
            case("T31 a name holding ' b/' is read whole: its lines are scanned, not exempt by a borrowed path",
                 any("M stop real" in l and "docs/x b/" + SELF_EXEMPT + ":1 " in l for l in m_lines(body, "P4-path"))
                 and any("M stop real" in l for l in m_lines(body, "P9-secret")))
            case("T32 a name holding ' b/crates/' is read whole: its uuid line is placed at that name",
                 any("M judge advisory" in l and "docs/y b/crates/z.md:" in l for l in m_lines(body, "P2-uuid")))
            case("T33 a quoted non-ASCII name: its path name and its lines are scanned",
                 any("M stop real" in l and "(path name)" in l for l in m_lines(body, "P4-path")) and
                 any("pad-\u00e9.md:2 " in l for l in m_lines(body, "P10-desk-id")))
            case("T34 a NUL past byte 8000 does not hide the lines after it",
                 any("docs/nul.txt:3 " in l for l in m_lines(body, "P10-desk-id")))
            case("T35 a short UTF-16 blob with no BOM is scanned decoded",
                 any("short16.bin (decoded" in l for l in m_lines(body, "P9-secret")))
            rc, body, _ = run(["--commit", rc_])
            case("T36 a renamed file's added line is placed at its new name",
                 any("docs/c b.md:2 " in l for l in m_lines(body, "P10-desk-id")))
            rc, body, _ = run(["--commit", pc, "--public"])
            case("T37 public mode prints a path a class matches by its hash, never its name",
                 ("10." + "1.2.3") not in body and "<path sha256 " in body)
            amb = os.path.join(tmp, "amb.patch")
            with open(amb, "wb") as f:
                f.write(b"diff --git a/p b/q b/r b/s\nsimilarity index 90%\nrename from p b/q\nrename to r b/s\n"
                        b"@@ -1 +1,2 @@\n one\n+" + (DESK + "34").encode() + b"\n")
            rc, body, _ = run(["--patch", amb])
            case("T38 a --patch header that names its path ambiguously is exit 2", rc == 2)
            # the index: binaries and UTF-16 staged, and the index git commit builds in a temporary file
            g("checkout", "-q", "-B", "st", base)
            write("img2.bin", b"\x00\x01PNG\x00 " + sec.encode() + b" \x00\n")
            write("ps2.log", ("\ufeffhome " + HOME + "\r\n").encode("utf-16-le"))
            g("add", "img2.bin", "ps2.log")
            rc, body, _ = run(["--staged", "--message", os.path.join(tmp, "classes.tsv")])
            case("T39 --staged scans a staged binary blob",
                 any("img2.bin (binary)" in l and "M stop real" in l for l in m_lines(body, "P9-secret")))
            case("T40 --staged scans a staged UTF-16 file decoded",
                 any("ps2.log (decoded" in l and "M stop real" in l for l in m_lines(body, "P4-path")))
            g("reset", "-q")
            tmpidx = os.path.join(tmp, "partial-index")
            shutil.copy(os.path.join(repo, ".git", "index"), tmpidx)
            write("only-in-temp.md", ("note " + DESK + "35\n").encode())
            subprocess.run(["git", "-C", repo, "add", "only-in-temp.md"], env=dict(env, GIT_INDEX_FILE=tmpidx),
                           capture_output=True)
            rc, body, _ = run(["--staged", "--index-file", tmpidx, "--message", os.path.join(tmp, "classes.tsv")],
                              {"GIT_INDEX_FILE": tmpidx})
            case("T41 --staged reads the index it is named (git commit's temporary one)",
                 any("only-in-temp.md:1 " in l for l in m_lines(body, "P10-desk-id")))
            for f in ("img2.bin", "ps2.log", "only-in-temp.md"):
                if os.path.exists(os.path.join(repo, f)):
                    os.remove(os.path.join(repo, f))  # untracked leftovers in the throwaway repository
            # file names git would read as pathspec magic: each file's own diff is still its own
            g("checkout", "-q", "-B", "mg", base)
            for name, n_ in ((":(glob)zz", "36"), (":(exclude)*", "37"), ("plain.txt", "38")):
                write(name, ("one " + DESK + n_ + "\n").encode())
            g("add", "-A")

            def magic_read(body):
                p10 = m_lines(body, "P10-desk-id")
                return all(any("M stop real" in l and " %s:1 " % nm in l for l in p10)
                           for nm in (":(glob)zz", ":(exclude)*", "plain.txt"))
            rc, body, _ = run(["--staged", "--message", os.path.join(tmp, "classes.tsv")])
            case("T42 --staged: files named like pathspec magic (glob, exclude) are read and refused",
                 rc == 1 and magic_read(body))
            g("commit", "-q", "-m", "magic names")
            mc = g("rev-parse", "HEAD")
            rc, body, _ = run(["--commit", mc])
            case("T43 --commit: files named like pathspec magic (glob, exclude) are read and refused",
                 rc == 1 and magic_read(body))
            had = "literal-pathspec" in DISABLE
            DISABLE.add("literal-pathspec")
            try:
                rc, body, _ = run(["--commit", mc])
            finally:
                if not had:
                    DISABLE.discard("literal-pathspec")
            case("T44 a changed file whose own diff names no file is exit 2 (shown with literal pathspecs off)",
                 rc == 2)
            qp = os.path.join(tmp, "quoted.patch")
            qn = b'"b/docs/q\\\\\\" b/crates/z.md"'
            with open(qp, "wb") as f:
                f.write(b"diff --git " + qn.replace(b'"b/', b'"a/', 1) + b" " + qn + b"\nnew file mode 100644\n"
                        b"--- /dev/null\n+++ " + qn + b"\n@@ -0,0 +1 @@\n+id " + uuid.encode() + b"\n")
            rc, body, _ = run(["--patch", qp])
            case("T45 a --patch quoted name: a quote after three backslashes is escaped (the uuid line is placed at "
                 "the whole name)", any("M judge advisory" in l and ' docs/q\\" b/crates/z.md:1 ' in l
                                        for l in m_lines(body, "P2-uuid")))
            # the TRACKED secret class: a prefix is a hit only with 20 key characters after it
            keys = os.path.join(tmp, "keys.txt")
            forms = [("sk" + "-ant-", "api03-" + "A" * 14), ("github" + "_pat_", "11A" + "b" * 17),
                     ("xo" + "xb-", "1234-" + "c" * 15)]
            with open(keys, "w") as f:
                for pre, k in forms:
                    f.write("bare %s\nshort %s%s\nfull %s%s\n" % (pre, pre, k[:19], pre, k))
            rc, body, _ = run(["--file", keys, "--classes", os.path.join(HERE, "disclosure-classes.tsv")])
            p9 = m_lines(body, "P9-secret")
            hit = {int(l.split("keys.txt line ", 1)[1].split()[0]): l.startswith("M stop real") for l in p9
                   if "keys.txt line " in l}
            for i, (pre, _) in enumerate(forms):
                n0 = 3 * i + 1  # its bare, short and full lines
                case("T%d the tracked secret class: %s bare, or with 19 key characters, is no hit" % (47 + 2 * i, pre),
                     rc in (0, 1) and n0 not in hit and n0 + 1 not in hit)
                case("T%d the tracked secret class: %s with 20 key characters is a real stop" % (48 + 2 * i, pre),
                     hit.get(n0 + 2) is True)
            # the TRACKED class file: a uuid is listed, never a real hit; it has no rr- id, role word or desk id class
            ids = os.path.join(tmp, "ids.txt")
            with open(ids, "w") as f:
                f.write("attachment %s\nper %sx-1, the operator, %s5\n" % (uuid, RR, DESK))
            rc, body, _ = run(["--file", ids, "--classes", os.path.join(HERE, "disclosure-classes.tsv")])
            case("T53 the tracked class file: a uuid in a text is a JUDGE line, never a real hit",
                 any(l.startswith("M judge advisory") for l in m_lines(body, "P2-uuid")) and "M stop real" not in body)
            case("T54 the tracked class file: an rr- id, a role word and a desk id match no class",
                 any("ids.txt line 1" in l for l in m_lines(body, "P2-uuid")) and
                 not [l for l in body.splitlines() if l.startswith("M ") and "ids.txt line 2" in l])
            # tracked-path judges every Claude-folder path on a line, not only the repository-relative ones
            mixed = os.path.join(tmp, "mixed.txt")
            with open(mixed, "w") as f:
                f.write("see %srules/kept.md and ~/%sprojects/x\nsee %srules/kept.md and %srules/kept.md\n" % ((CL,) * 4))
            rc, body, _ = run(["--file", mixed])
            p4 = m_lines(body, "P4-path")
            case("T55 tracked-path: a ~/ path beside a tracked one is an advisory stop",
                 any(l.startswith("M stop advisory") and "mixed.txt line 1" in l for l in p4))
            case("T56 tracked-path: a line with two tracked paths is ruled",
                 any(l.startswith("M ok") and "mixed.txt line 2" in l for l in p4))
            g("checkout", "-q", "main")

        cases()
        controls = [("empty-input", "T15"), ("name-clash", "T16"), ("required-list", "T17"),
                    ("public-mode", "T14"), ("self-exempt", "T10"), ("reserved", "T7"), ("utf16", "T26"),
                    ("uuid-listed", "T29"), ("uuid-listed", "T53"), ("secret-real", "T30"), ("grep-a", "T34"),
                    ("utf16-short", "T35"), ("public-path", "T37"), ("header-guess", "T38"),
                    ("literal-pathspec", "T42"), ("literal-pathspec", "T43"), ("no-header", "T44"),
                    ("mixed-path", "T55")]
        control_results = []
        for mech, cid in controls:
            DISABLE.clear()
            DISABLE.add(mech)
            saved = list(results)
            results.clear()
            try:
                cases()
            except RuntimeError:
                pass
            failed = [nm for nm, ok in results if nm.startswith(cid + " ") and not ok]
            control_results.append(("CONTROL %s disabled -> %s fails" % (mech, cid), bool(failed)))
            results.clear()
            results.extend(saved)
        DISABLE.clear()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    ok_all = bool(results)
    for name, ok in results + control_results:
        ok_all = ok_all and ok
        print("%s  %s" % ("PASS" if ok else "FAIL", name))
    print("check-disclosure --test: %s (%d cases, %d controls)" % ("PASS" if ok_all else "FAIL", len(results),
                                                                    len(control_results)))
    return 0 if ok_all else 1


def parser():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--out")
    ap.add_argument("--repo", default=".")
    ap.add_argument("--tree")
    ap.add_argument("--config-repo")
    ap.add_argument("--classes", default=os.path.join(HERE, "disclosure-classes.tsv"))
    ap.add_argument("--address-ok", action="store_true")
    ap.add_argument("--public", action="store_true")
    ap.add_argument("--commit", action="append")
    ap.add_argument("--range", action="append")
    ap.add_argument("--patch", action="append")
    ap.add_argument("--staged", action="store_true")
    ap.add_argument("--index-file")
    ap.add_argument("--message", action="append")
    ap.add_argument("--file", action="append")
    ap.add_argument("--test", action="store_true")
    return ap


def main():
    a = parser().parse_args()
    if a.test:
        return self_test()
    if not a.out:
        sys.stderr.write("check-disclosure: ERROR: --out is required\n")
        return 2
    try:
        return main_scan(a)
    except (InputError, OSError) as e:
        sys.stderr.write("check-disclosure: ERROR: %s\n" % e)
        return 2


if __name__ == "__main__":
    sys.exit(main())
