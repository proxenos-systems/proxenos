#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# python3 >= 3.9, standard library only; run through scripts/checks.sh.
"""The checks a commit, a push and a post need, as one command (the engine behind scripts/checks.sh).

Stages (each writes ONE report, prints its sha256 and one verdict line):
  staged  --msg FILE [--approved-msg-sha256 H] [--approved-diff-sha256 H] [--accepted-copy FILE]
          [--lint auto|always|never] [--local-base]
      the index and the message file, before `git commit`. The commit-msg hook runs it, with --local-base. During
      a merge (MERGE_HEAD present) it reads one line, "merge in progress: judged at its commit": a merge in progress is
      NOT scanned here; the range stage judges the merge commit's own lines. Below git's own cut line (a
      scissors line followed by git's "Do not modify" comment, as `commit -v` writes) nothing is read when the
      hook judges an edited message (git's GIT_EDITOR is not ":"); git stores it whole otherwise, and it is read. An
      edited message under git's default cleanup is also read without its comment lines, which git drops. With no merge, it judges the head with the
      staged patch (never the worktree's unstaged bytes). git runs no commit-msg hook for `git cherry-pick` or
      `git revert --no-edit` (measured, git 2.54.0), so this stage never sees those commits; range reads them. With
      no commit yet (an unborn HEAD) it judges the staged files against the empty tree and says so; it is not a crash;
      r3 (the change text) is SKIPPED there, with no commit to resolve it against.
  commit  [--sha SHA] [--approved-msg FILE] [--approved-msg-sha256 H] [--approved-diff-sha256 H]
          [--approved-patch FILE] [--file PATH SHA256]... [--prior-head SHA]
      one commit, right after `git commit`; a merge commit is judged with both parents.
  range   [--head SHA] [--branch NAME] [--batch FILE]...
      the commits base..head, judged on a throwaway merge of the head with the freshly fetched base, as CI
      judges the PR's merge ref. Read-only on --repo.
  post    --pr N --file F --accepted-sha256 H --head SHA [--reply ID (--fixed SHA | --not-changed) | --comment]
          [--accepted-copy FILE] [--post | --dry-run]
      a PR body, a reply on a review thread, or a plain PR comment. Without --post it posts NOTHING (a
      check-only run; --dry-run means the same). Its report's first line names the run.
  --self-test [--keep]   plants on throwaway clones of THIS repository (rows that need main's own content)
  --test                 hermetic: a throwaway repository of its own, no network (CI does not run it yet)
Every stage takes --repo DIR, --base REF, --pr N, --out-dir DIR, --remote-url URL, --public.

The base: --base REF; else the PR's base branch when --pr names a PR or one is found for the branch (gh);
else main. Every stage merges the fetched base, and range's commits are base..head. The header names the
base, its sha and where it came from. A fetch that fails is a FAIL: a stale base reproduces the drift the
merge exists to catch. The one exception is staged --local-base, the commit-msg hook's form, so a commit makes
no network call: no gh call (the base is --base, else main) and no fetch; it merges the local origin/<base>,
and the header names it as local and not fetched. With no local origin/<base> it is a FAIL and the stage takes
its no-merge fallback, whose scan still refuses a real hit. A hand run, range and CI keep the fresh fetch.
What a range changes (rows rX, r10, r14, rL and r20) is read from the merge base of the head and the base, not
from the base's tip: what main did since the fork is not the branch's change. The header names that commit. With
several merge bases (read from one of them, a change the branch makes can show as none) the report is a FAIL (row
rB) and ends there. With none, git refuses the merge before that: row rM is the FAIL, and rB stands behind it.

Row verdicts: PASS; JUDGE (a reader rules on the listed lines); FAIL; SKIPPED (the row could not run:
never a pass); N/A (the row does not apply, with the reason); WAIVERS (range: answered-stop lines the range
adds, listed). The report's verdict is the worst row: FAIL > SKIPPED (printed INCOMPLETE) > WAIVERS ADDED >
JUDGE > PASS. Exit: 0 PASS, JUDGE or WAIVERS ADDED; 1 FAIL or INCOMPLETE; 2 an input error (a required
private list missing included); 3 (staged) a REAL HIT: a scan line to fix before committing.

Local-only rows (approved hashes, the census FLAG, trailer run heads, run heads, the accepted copy) read
inputs that live only on a maintainer's machine. In public mode (`CI` set, or --public) they are N/A,
"local-only row"; locally, a missing input is SKIPPED. Public mode prints class, path:line and counts for
scan lines, never a matched line, and names files by base name.

Answered stops. A `stop:` line a maintainer's ruling answered passes when docs/decisions/answered/
<branch>.tsv (branch `/` read as `-`) holds `class<TAB>place<TAB>sha256 of the line<TAB>ruling id` and the
ruling id has its ledger row; or, locally, when the report it appeared in is listed by sha256, with the
ruling id, in answered.txt beside the reports. Lines the range itself adds to that file are WAIVERS,
listed in their own section, in public mode too. Where git config proxenos.privatePatterns is `required`,
an added waiver that no listed report answered is itself a stop.

Local inputs (git config keys, never tracked): proxenos.checks.census (the census file whose section 3
lists the files a FLAG names) and proxenos.checks.census.sha256.

Reports are deterministic text (no clock, no temporary path), written once to the out dir (default: the
primary checkout's .claude/checks/; public mode: ./checks-reports/), never overwritten, with the wrapped
tools' raw outputs beside them in <report>.raw/. Nothing else is written to --repo's worktree or index (public
mode run from the worktree root, as the commit-msg hook runs it, writes ./checks-reports/ there, which
.gitignore ignores): git objects live in a throwaway `git clone --shared` under $TMPDIR, deleted at exit
(--keep keeps it).

The tools run from the merge (the bytes CI runs): .githooks/commit-msg, scripts/check-change-text.py,
scripts/check-disclosure.py (these two load scripts/gitpath.py from beside them), scripts/check-commit.sh,
scripts/check-private-addresses.py, tools/tracker/tracker.mjs, tools/evidence/evidence.mjs,
tools/review/threads.sh. Children run with PROXENOS_CHECKS_INNER=1, so the merge's commit-msg hook does not call
this command again, and without the variables git exports to a hook (GIT_INDEX_FILE, GIT_DIR and the rest), so
nothing reads or writes the committer's index or repository; the staged diff is read from the index git commit
names, explicitly.
The throwaway's own git calls read no global or system git config, no config passed through the environment, and
no attributes file outside the tree (the base fetch excepted: it keeps the committer's config for credentials, so
a url.insteadOf there can rewrite which main is fetched).
"""
import argparse
import contextlib
import difflib
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
GH = os.environ.get("CHECKS_GH") or "gh"  # a test override; row rT names it
GH_REPO = os.environ.get("CHECKS_GH_REPO") or "proxenos-systems/proxenos"
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"

RANK = {"PASS": 0, "N/A": 0, "JUDGE": 1, "WAIVERS": 2, "SKIPPED": 3, "FAIL": 4}
RUN_ID = re.compile(r"\b\d{8}-\d{6}Z-\d+-\d{6}\b")
RR_ID = re.compile(r"\brr-[a-z0-9]+(?:-[a-z0-9]+)+")
IDENT = re.compile(r"`(?:[A-Za-z0-9_]+::)*([a-z][a-z0-9]*(?:_[a-z0-9]+)+)`")
SELF_CHANGE = re.compile(r"^(scripts/checks\.(sh|py)$|scripts/check-[^/]*\.(py|sh)$|scripts/disclosure-classes\.tsv$|"
                         r"\.githooks/|tools/tracker/|tools/evidence/|\.github/workflows/)")
LINT_AUTO = re.compile(r"^(docs/|tools/|scripts/|changelog\.d/|CLAUDE\.md$|\.claude/rules/|\.githooks/)")
REPLY_LEADS = ("**Fixed in", "**Not changed.**", "**Not changed, awaiting ruling.**")
ROW_MARKERS = ("Spent.", "Superseded by ", "Partly superseded by ", "Source not recovered.")
LEDGER_PATH = re.compile(r"^docs/decisions/(rulings\.md|pending/[^/]+\.md)$")
ROW_LINE = re.compile(r"^\|\s*(rr-[a-z0-9]+(?:-[a-z0-9]+)+)\s*\|")
INNER = {"PROXENOS_CHECKS_INNER": "1"}
CONTROL = re.compile(r"[\x00-\x08\x0a-\x1f\x7f-\x9f\u2028\u2029]")  # a tab stays
SCISSORS = b"# ------------------------ >8 ------------------------"
CUT_COMMENT = b"# Do not modify or remove the line above."


def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()


def sha256_file(path):
    with open(path, "rb") as f:
        return sha256_bytes(f.read())


# git exports these to a hook; inherited, they would point every git call (the throwaway clone's checkout and merge
# included) at the committer's index and repository. Every child runs without them; the one read of the index git
# commit is building names it explicitly (index_env).
GIT_HOOK_ENV = ("GIT_INDEX_FILE", "GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX")


def index_env():
    """The index git commit is building (a temporary one for `commit <paths>` or `commit -a`), for reads of it."""
    idx = os.environ.get("GIT_INDEX_FILE")
    return {"GIT_INDEX_FILE": os.path.abspath(idx)} if idx else {}


# The trial's git reads what CI's reads: no global or system config (core.attributesFile included, and the XDG
# attributes file git reads when that key is unset), no system attributes file, and no GIT_* variable of the
# committer's (config, GIT_ATTR_SOURCE, GIT_TEMPLATE_DIR and the rest). Only the throwaway clone's own config, the
# tree's .gitattributes and the -c values given here reach it; its clone and init take no template (--template=).
TRIAL_GIT_ENV = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "GIT_ATTR_NOSYSTEM": "1",
                 "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "core.attributesFile", "GIT_CONFIG_VALUE_0": os.devnull}


def run(cmd, cwd=None, inp=None, env_extra=None, timeout=None, isolate=False):
    env = {k: v for k, v in os.environ.items() if k not in GIT_HOOK_ENV and not (isolate and k.startswith("GIT_"))}
    env["LC_ALL"] = "C"
    env["GIT_TERMINAL_PROMPT"] = "0"
    env.update(INNER)
    if isolate:
        env.update(TRIAL_GIT_ENV)
    if env_extra:
        env.update(env_extra)
    try:
        p = subprocess.run(cmd, cwd=cwd, input=inp, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env,
                           timeout=timeout)
    except subprocess.TimeoutExpired:
        return 124, b"", b"timed out"
    except OSError as e:
        return 127, b"", str(e).encode()
    return p.returncode, p.stdout, p.stderr


def git(repo, *args, inp=None, env_extra=None):
    # Literal pathspecs: a file name passed after `--` (test_fns_added) is never read as `:(glob)` or
    # `:(exclude)` magic. Set per call, not in run(): check-change-text.py, which run() starts, needs `:(exclude)`.
    return run(["git", "--literal-pathspecs", "-C", repo] + list(args), inp=inp, env_extra=env_extra)


def git_out(repo, *args):
    rc, out, err = git(repo, *args)
    if rc != 0:
        raise RuntimeError("git %s: %s" % (" ".join(args), err.decode(errors="replace").strip()))
    return out.decode(errors="replace").strip()


def tail(b, n=25):
    return b.decode(errors="replace").rstrip("\n").splitlines()[-n:]


def is_public(a):
    return bool(getattr(a, "public", False) or os.environ.get("CI"))


class Report:
    def __init__(self, stage, public=False):
        self.stage = stage
        self.public = public
        self.first = None
        self.header = []
        self.rows = []
        self.sections = []

    def row(self, rid, title, verdict, lines=()):
        assert verdict in RANK, verdict
        # one line each, also with a line break in a file's name
        lines = [CONTROL.sub(lambda m: m.group().encode("unicode_escape").decode(), l) for l in lines]
        self.rows.append((rid, title, verdict, lines))
        return verdict

    def verdict(self):
        worst = max([RANK[v] for _, _, v, _ in self.rows] or [0])
        if worst == RANK["WAIVERS"]:
            n = sum(len([l for l in r[3] if l.startswith("waiver:")]) for r in self.rows if r[2] == "WAIVERS")
            return "WAIVERS ADDED: %d" % n
        return {0: "PASS", 1: "JUDGE", 3: "INCOMPLETE", 4: "FAIL"}[worst]

    def text(self):
        out = []
        if self.first:
            out.append(self.first)
        out.append("# checks %s report%s" % (self.stage, " (public mode)" if self.public else ""))
        out += ["# " + h for h in self.header]
        out.append("")
        for rid, title, v, lines in self.rows:
            out.append("%-4s %-8s %s" % (rid, v, title))
            out += ["       " + l for l in lines]
        out.append("")
        judge = [r for r in self.rows if r[2] == "JUDGE"]
        out.append("VERDICT: %s (rows: %s)" % (self.verdict(), " ".join("%s=%s" % (r[0], r[2]) for r in self.rows)))
        if judge:
            out.append("JUDGE: %d lines in rows %s" % (sum(max(1, len(r[3])) for r in judge),
                                                       " ".join(r[0] for r in judge)))
        for title, lines in self.sections:
            out.append("")
            out.append("## " + title)
            out += lines
        out.append("")
        out.append("## Lines for comparison (one per line of a FAIL, JUDGE, WAIVERS or SKIPPED row; info lines left out)")
        for rid, title, v, lines in self.rows:
            if v in ("FAIL", "JUDGE", "SKIPPED", "WAIVERS"):
                for l in (lines or ["(row %s, no lines)" % v]):
                    if not l.startswith(("info:", "advisory:")):
                        out.append("L %s %s" % (rid, l))
        return "\n".join(out) + "\n"

    def save(self, out_dir, head):
        os.makedirs(out_dir, exist_ok=True)
        body = self.text().encode()
        n = 1
        while True:
            path = os.path.join(out_dir, "%s-%s-%d.txt" % (self.stage, (head or "none")[:12], n))
            try:
                fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o444)
            except FileExistsError:
                n += 1
                continue
            with os.fdopen(fd, "wb") as f:
                f.write(body)
            return path, sha256_bytes(body)


def stdout_summary(rep, path, digest):
    if rep.first:
        print(rep.first)
    # Public mode names the report relative to the working directory (its out dir is ./checks-reports/), never by a
    # path of this machine; the commit-msg hook reads it from there.
    print("checks %s: report %s" % (rep.stage, os.path.relpath(path) if rep.public else path))
    print("sha256 %s" % digest)
    for rid, title, v, lines in rep.rows:
        if v in ("FAIL", "SKIPPED", "JUDGE", "WAIVERS"):
            real = sum(1 for l in lines if l.startswith("real hit:"))
            stop = " (stop lines: %d)" % sum(1 for l in lines if l.startswith("stop:")) if any(
                l.startswith("stop:") for l in lines) else ""
            print("  %-4s %-8s %s: %d line(s)%s%s" % (rid, v, title, len(lines), stop,
                                                    " (REAL HITS: %d)" % real if real else ""))
    v = rep.verdict()
    judge = [r for r in rep.rows if r[2] == "JUDGE"]
    print("VERDICT: %s%s" % (v, (": %d lines" % sum(max(1, len(r[3])) for r in judge)) if v == "JUDGE" else ""))


def finish(rep, out_dir, head, raw_tmp, real_hits=0, input_error=False):
    path, digest = rep.save(out_dir, head)
    if raw_tmp and os.path.isdir(raw_tmp) and os.listdir(raw_tmp) and not rep.public:
        shutil.copytree(raw_tmp, path[:-4] + ".raw")
    stdout_summary(rep, path, digest)
    if input_error:
        return 2
    if real_hits:
        print("REAL HITS: %d (fix before committing; the lines are in the report)" % real_hits)
        return 3
    return 1 if rep.verdict() in ("FAIL", "INCOMPLETE") else 0


def default_out_dir(repo, public):
    if public:
        return os.path.join(os.getcwd(), "checks-reports")
    common = os.path.abspath(os.path.join(repo, git_out(repo, "rev-parse", "--git-common-dir")))
    return os.path.join(os.path.dirname(common), ".claude", "checks")


def remote_url(repo, given):
    if given:
        return given
    rc, out, _ = git(repo, "remote", "get-url", "origin")
    return out.decode().strip() if rc == 0 else ""


def current_branch(repo):
    rc, out, _ = git(repo, "symbolic-ref", "-q", "--short", "HEAD")
    return out.decode().strip() if rc == 0 else ""


def gh_json(args, timeout=30):
    rc, out, err = run([GH] + args, timeout=timeout)
    if rc != 0:
        return None, " ".join(tail(err, 1)) or "gh exit %d" % rc
    try:
        return json.loads(out or b"{}"), ""
    except ValueError:
        return None, "gh printed no JSON"


def resolve_base(repo, a):
    """-> (base ref, where it came from)."""
    if a.base:
        return a.base, "--base"
    if getattr(a, "local_base", False):
        return "main", "main (--local-base: no PR lookup)"
    pr = getattr(a, "pr", None)
    target = str(pr) if pr else current_branch(repo)
    if target:
        data, why = gh_json(["pr", "view", target, "--repo", GH_REPO, "--json", "baseRefName,number"])
        if data and data.get("baseRefName"):
            return data["baseRefName"], "PR #%s's base branch" % data.get("number", pr)
        return "main", "main (no PR found for %s: %s)" % ("#" + target if pr else "the branch", why or "none")
    return "main", "main (detached HEAD, no PR named)"


def row_overrides(rep, a):
    seen = [v for v in ("CHECKS_GH", "CHECKS_GH_REPO", "CHECKS_THREADS") if os.environ.get(v)]
    if getattr(a, "remote_url", None):
        seen.append("--remote-url")
    if seen:
        return rep.row("rT", "overrides in effect (a report made with one is never a PASS)", "JUDGE",
                       ["override: " + x for x in seen])
    return rep.row("rT", "overrides in effect", "PASS", ["info: none"])


# The trial applies the staged patch as git's defaults read it: a committer's apply.whitespace=error refuses a
# patch the index holds, and apply.ignoreWhitespace lets one apply over a base whose lines differ (drift).
APPLY_PINS = ("--whitespace=nowarn", "--no-ignore-whitespace")


class Trial:
    """A throwaway --shared clone of --repo's objects, at a head merged with the freshly fetched base (or, local,
    with --repo's own origin/<base>)."""

    def __init__(self, repo, url, base, base_why, keep=False, local=False):
        self.repo = repo
        self.common = os.path.abspath(os.path.join(repo, git_out(repo, "rev-parse", "--git-common-dir")))
        self.url = url
        self.base = base
        self.base_why = base_why
        self.keep = keep
        self.local = local
        self.tmp = tempfile.mkdtemp(prefix="checks-")
        self.dir = os.path.join(self.tmp, "trial")
        self.base_tip = None
        self.base_read = None  # how build read the base: "fetched", or how it was read without a fetch
        self.merged = False

    def git(self, *args, inp=None):
        """A git call in the throwaway repository, isolated from the committer's config (TRIAL_GIT_ENV)."""
        return run(["git", "--literal-pathspecs", "-C", self.dir] + list(args), inp=inp, isolate=True)

    def merge_base(self, head):
        """The merge base of head and the base tip once the merge is made (check-change-text's --range-base: an owed
        or future id whose file the branch deletes reads FOUND), else None."""
        if not self.merged:
            return None
        rc, out, _ = self.git("merge-base", head, self.base_tip)
        return out.decode().strip() if rc == 0 else None

    def no_fail(self):
        """Why a NOT FOUND owed or future id read at this merge is JUDGE, never FAIL: the base was not fetched, so an
        id filed on main since reads NOT FOUND (rr-900-review1-triage-1, rr-tf-delta2-triage-1). None when the base
        was fetched, or when build made no merge: row_factcheck then reads the ids at the head and says so."""
        if not self.merged or self.base_read == "fetched":
            return None
        if self.base_read == "a commit, not fetched":
            return ("--base %s: the base is a commit, not fetched, so an id filed on main after it reads NOT FOUND (run "
                    "with a branch base)" % self.base)
        return ("--local-base: the base is this clone's origin/%s, not fetched, so an id filed on main since the last "
                "fetch reads NOT FOUND (fetch, then run staged without --local-base)" % self.base)

    def merge_tree(self):
        """The tree of the trial merge, with the staged patch when one was applied, once made, else None:
        check-change-text's --ids-head, so owed and future ids are read where the other rows judge
        (rr-text-forms-r1-triage-1, rr-text-forms-staged-merge-1). write-tree writes into the throwaway clone only."""
        if not self.merged:
            return None
        rc, out, _ = self.git("write-tree")
        return out.decode().strip() if rc == 0 else None

    def masked(self, rep, b, n):
        """git's own last n output lines; in public mode the local paths git names in its errors (`cannot mkdir
        <dir>`, a clone's source) are masked: the throwaway directory and the repository's own (its work tree and
        its common git directory), each as given and as resolved, the longest first. Residuals, none of which
        changes a verdict: a TMPDIR whose name is not UTF-8 (Linux) no longer matches once tail() has decoded it with
        replacements; on Windows git can spell the path with forward slashes or as an 8.3 short name; the match is
        a plain substring, so a very short path (a repository at /src) also rewrites other text that holds it; and
        the fetch row's lines can name a local --remote-url path, which is not masked."""
        lines = tail(b, n)
        if rep.public:
            names = {}
            for d, name in ((self.repo, "<repo>"), (self.common, "<repo-git-dir>"), (self.tmp, "<throwaway>")):
                for spelling in (os.path.abspath(d), os.path.realpath(d)):
                    names[spelling] = name
            for d in sorted(names, key=len, reverse=True):
                lines = [l.replace(d, names[d]) for l in lines]
        return lines

    def git_lines(self, rep, err, n):
        return ["git: " + l for l in self.masked(rep, err, n)]

    def close(self):
        if self.keep:
            print("checks: kept %s" % self.tmp, file=sys.stderr)
        else:
            shutil.rmtree(self.tmp, ignore_errors=True)

    def build(self, rep, head, patch=None):
        title = "merge the local base, not fetched (throwaway clone)" if self.local else \
            "fetch the base and merge it (throwaway clone)"
        rc, _, err = run(["git", "clone", "-q", "--template=", "--shared", "--no-checkout", self.common, self.dir],
                          isolate=True)
        if rc != 0:
            rep.row("rM", title, "FAIL", ["clone failed: " + l[5:] for l in self.git_lines(rep, err, 5)])
            return False
        if re.fullmatch(r"[0-9a-f]{7,40}", self.base) and self.git("rev-parse", "-q", "--verify",
                                                                   self.base + "^{commit}")[0] == 0:
            self.base_tip = self.git("rev-parse", self.base + "^{commit}")[1].decode().strip()
            fetched = "a commit, not fetched"
        elif self.local:
            ref = "refs/remotes/origin/" + self.base
            tip = git(self.repo, "rev-parse", "-q", "--verify", ref + "^{commit}")[1].decode().strip()
            if not tip:
                rep.header.append("base %s (%s): the local origin/%s is absent (--local-base: not fetched)" % (
                    self.base, self.base_why, self.base))
                rep.row("rM", title, "FAIL", ["--local-base: the local origin/%s is absent and nothing is fetched: "
                                              "judged without the merge" % self.base])
                return False
            self.base_tip = tip
            fetched = "the local origin/%s, not fetched" % self.base
        else:
            # Bounded: a stalled network must not hang a hand run (the commit-msg hook passes --local-base). Not
            # isolated: it only brings content-addressed objects in, and on a private remote it needs the user's
            # credential helper, which may sit in the system config. Residual: a user or system url.insteadOf can
            # rewrite the remote, so the trial would fetch a different main; the committer's own fetch follows it too.
            rc, _, err = run(["git", "-C", self.dir, "fetch", "-q", "--no-tags", self.url,
                              "+refs/heads/%s:refs/remotes/base" % self.base], timeout=120)
            if rc != 0:
                local = git(self.repo, "rev-parse", "-q", "--verify", "refs/remotes/origin/" + self.base)[1] \
                    .decode().strip()
                rep.header.append("base %s (%s): fetch FAILED" % (self.base, self.base_why))
                rep.row("rM", title, "FAIL",
                        ["fetch of %s from the remote failed; the local origin/%s is %s: a stale base reproduces "
                         "the drift this merge exists to catch" % (self.base, self.base, local or "absent")]
                        + self.git_lines(rep, err, 3))
                return False
            self.base_tip = self.git("rev-parse", "refs/remotes/base")[1].decode().strip()
            fetched = "fetched"
        self.base_read = fetched
        rep.header.append("base %s at %s (%s; %s)" % (self.base, self.base_tip, self.base_why, fetched))
        rc, _, err = self.git("checkout", "-q", "--detach", head)
        if rc != 0:
            rep.row("rM", title, "FAIL", ["checkout of %s failed: %s" % (head, " ".join(self.masked(rep, err, 2)))])
            return False
        rc, out, err = run(isolate=True, cmd=["git", "-C", self.dir, "-c", "commit.gpgsign=false", "-c", "user.name=checks",
                            "-c", "user.email=checks@checks.invalid", "merge", "-q", "--no-edit", self.base_tip])
        if rc != 0:
            why = "the merge of %s with the base %s %s conflicts (CI could not run either): merge the base first"
            if self.git("merge-base", head, self.base_tip)[0] == 1:
                why = "%s and the base %s %s have no merge base: git refuses to merge them (CI could not run either)"
            rep.row("rM", title, "FAIL", [why % (head[:12], self.base, self.base_tip[:12])]
                    + self.masked(rep, out + err, 6))
            return False
        self.merged = True
        lines = ["head %s merged with the base %s %s" % (head, self.base, self.base_tip)]
        if patch is not None and patch.strip():
            rc, _, err = self.git("apply", "--index", *APPLY_PINS, "-", inp=patch)
            if rc != 0:
                rep.row("rM", title, "FAIL", lines + ["the staged patch does not apply on that merge: merge the base "
                                                      "first"] + self.masked(rep, err, 4))
                self.merged = False
                return False
            lines.append("staged patch applied on the merge")
        rep.row("rM", title, "PASS", lines)
        return True

    def unborn(self, rep, patch):
        """No commit yet (an unborn HEAD): an empty repository with the staged patch applied, which is the whole index
        against the empty tree. -> True when the patch applied; False when it did not (the repository stays empty)
        or when git init failed (an rM FAIL that names it, and no repository)."""
        rc, _, err = run(["git", "init", "-q", "--template=", self.dir], isolate=True)
        if rc != 0:
            rep.row("rM", "merge the base (throwaway clone)", "FAIL",
                    ["no commit yet (an unborn HEAD): git init of the throwaway repository failed"]
                    + self.git_lines(rep, err, 3))
            return False
        rep.row("rM", "merge the base (throwaway clone)", "N/A",
                ["no commit yet (an unborn HEAD): nothing to merge; judged against the empty tree"])
        return not patch.strip() or self.git("apply", "--index", *APPLY_PINS, "-", inp=patch)[0] == 0

    def fallback(self, head, patch):
        """No merge: the head with the staged patch, so what is judged is still the index's bytes, never the
        worktree's. -> True when that tree was made."""
        if not os.path.isdir(os.path.join(self.dir, ".git")):
            return False
        if self.git("checkout", "-q", "-f", "--detach", head)[0] != 0:
            return False
        return not patch.strip() or self.git("apply", "--index", *APPLY_PINS, "-", inp=patch)[0] == 0


# ---------------------------------------------------------------- messages and the ledger

def parse_trailers(msg_bytes):
    rc, out, _ = run(["git", "interpret-trailers", "--parse"], inp=msg_bytes)
    return out.decode(errors="replace").splitlines() if rc == 0 else []


def message_body(msg_text, trailers):
    lines = [l for l in msg_text.splitlines() if not l.startswith("#")]
    tset = set(t.strip() for t in trailers)
    paras, cur = [], []
    for l in lines:
        if l.strip() == "":
            if cur:
                paras.append(cur)
                cur = []
        else:
            cur.append(l)
    if cur:
        paras.append(cur)
    if paras and all(l.strip() in tset or l.startswith((" ", "\t")) for l in paras[-1]):
        paras = paras[:-1]
    return "\n".join("\n".join(p) for p in paras)


def ruling_trailer_ids(msg_text):
    ids = []
    for t in parse_trailers(msg_text.encode()):
        m = re.match(r"^Ruling:\s*(\S+)", t, re.I)
        if m:
            ids.append(m.group(1))
    return ids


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


def ledger_has_row(tree, rid):
    row = re.compile(r"^\|\s*" + re.escape(rid) + r"\s*\|", re.M)
    return any(row.search(t) for t in ledger_texts(tree))


def ledger_has_section(tree, rid):
    sec = re.compile(r"^###\s+" + re.escape(rid) + r"(?![a-z0-9-])", re.M)
    return any(sec.search(t) for t in ledger_texts(tree))


def added_ledger_rows(diff_text):
    out, path, n = [], None, 0
    for l in diff_text.splitlines():
        if l.startswith("+++ "):
            path = l[6:] if l.startswith("+++ b/") else None
            continue
        if l.startswith("--- ") or l.startswith("diff --git"):
            continue
        h = re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@", l)
        if h:
            n = int(h.group(1))
            continue
        if l.startswith("+"):
            m = ROW_LINE.match(l[1:])
            if path and LEDGER_PATH.match(path) and m:
                cells = l[1:].split("|")
                out.append((path, n, m.group(1), cells[3].strip() if len(cells) > 3 else ""))
            n += 1
        elif l.startswith(" "):
            n += 1
    return out


def ledger_diff(repo, *revs, env_extra=None):
    """The diff added_ledger_rows reads: explicit prefixes, a non-ASCII file name as it is, not quoted, and a moved
    file as one that is added."""
    return git(repo, "-c", "core.quotePath=false", "diff", "--no-renames", "--no-color", "--no-ext-diff",
               "--src-prefix=a/", "--dst-prefix=b/", *revs, env_extra=env_extra)[1].decode(errors="replace")


def row_ledger_form(rep, tree, diff_text, label):
    rows = added_ledger_rows(diff_text)
    title = "each ledger row the %s adds has a ### section or opens with a row-only marker" % label
    if not rows:
        return rep.row("rL", title, "N/A", ["no ledger row added"])
    bad = ["stop: %s:%d: %s has no ### section and its Decision cell opens with none of %s"
           % (p, n, rid, " / ".join(m.strip() for m in ROW_MARKERS)) for p, n, rid, dec in rows
           if not dec.startswith(ROW_MARKERS) and not ledger_has_section(tree, rid)]
    if bad:
        return rep.row("rL", title, "FAIL", bad)
    return rep.row("rL", title, "PASS", ["info: %d row(s)" % len(rows)])


def row_trailer_rows(rep, msg_text, tree, label):
    ids = ruling_trailer_ids(msg_text)
    title = "each Ruling: trailer id has its ledger row (%s)" % label
    if not ids:
        return rep.row("r6", title, "N/A", ["no Ruling: trailer"])
    missing = [i for i in ids if not ledger_has_row(tree, i)]
    if missing:
        return rep.row("r6", title, "FAIL", ["%s: no row in rulings.md or a pending fragment of the merge" % i
                                             for i in missing])
    return rep.row("r6", title, "PASS", ["%d id(s)" % len(ids)])


def row_body_ids(rep, msg_text, label):
    trailers = parse_trailers(msg_text.encode())
    tids = set(ruling_trailer_ids(msg_text))
    named = sorted(set(RR_ID.findall(message_body(msg_text, trailers))) - tids)
    title = "a ruling id the body names has its Ruling: trailer (%s)" % label
    if named:
        return rep.row("r7", title, "JUDGE", ["%s is named in the body with no Ruling: trailer: does the commit rest "
                                              "on it?" % i for i in named])
    return rep.row("r7", title, "PASS")


def row_body_length(rep, msg_text):
    n = len([l for l in msg_text.splitlines() if not l.startswith("#")])
    if n > 40:
        return rep.row("r19", "message body length", "JUDGE", ["%d lines, over 40: trim or say why" % n])
    return rep.row("r19", "message body length", "PASS", ["%d lines" % n])


# ---------------------------------------------------------------- tools from the merge

def tool(tree, rel):
    p = os.path.join(tree, rel)
    return p if os.path.isfile(p) else None


def row_hook(rep, tree, msg_path, label):
    title = "commit-msg hook (the merge's) on " + label
    hook = tool(tree, ".githooks/commit-msg")
    if not hook:
        return rep.row("r2", title, "SKIPPED", ["no .githooks/commit-msg in the merge"])
    rc, out, err = run(["bash", hook, msg_path], cwd=tree)
    text = (out + err).decode(errors="replace")
    if rc != 0:
        return rep.row("r2", title, "FAIL", tail(out + err, 12))
    if "SKIPPED" in text or "skipped" in text:
        return rep.row("r2", title, "SKIPPED", [l for l in text.splitlines() if "kip" in l][:5])
    return rep.row("r2", title, "PASS")


def row_address_diff(rep, tree, diff_bytes, label, raw):
    title = "address check on the added lines (%s)" % label
    open(os.path.join(raw, "address-check.diff"), "wb").write(diff_bytes)  # what the address check was given
    lint = tool(tree, "scripts/check-private-addresses.py")
    if not lint:
        rep.row("r14", title, "SKIPPED", ["no address script in the merge"])
        return False
    if not diff_bytes.strip():
        rep.row("r14", title, "N/A", ["no added lines"])
        return True
    rc, out, err = run(["python3", "-I", lint, "--diff"], cwd=tree, inp=diff_bytes)
    if rc != 0:
        rep.row("r14", title, "FAIL", tail(out + err, 10))
        return False
    rep.row("r14", title, "PASS")
    return True


def row_factcheck(rep, tree, raw, repo, head, text_path, patch_path=None, range_base=None, ids=None, no_fail=None):
    """A NOT FOUND id of a checked class FAILS only when ids names the merge's tree and the base was fetched (no_fail,
    Trial.no_fail, gives no reason): read anywhere else, it reads JUDGE with the reason, never FAIL
    (rr-text-forms-picks-1, rr-900-review1-triage-1, rr-tf-delta1-triage-1, rr-tf-delta2-triage-1)."""
    title = "change text: quoted strings, hashes, paths and ids exist where the text says"
    script = tool(tree, "scripts/check-change-text.py")
    if not script:
        return rep.row("r3", title, "SKIPPED", ["no scripts/check-change-text.py in the merge"])
    out_path = os.path.join(raw, "change-text-%d.txt" % len(os.listdir(raw)))
    cmd = ["python3", "-I", script, "--repo", repo, "--head", head, "--text", text_path, "--out", out_path]
    if patch_path:
        cmd += ["--diff", patch_path]
    if range_base:
        cmd += ["--range-base", range_base]
    if ids:
        cmd += ["--ids-repo", ids[0], "--ids-head", ids[1]]
    rc, out, err = run(cmd)
    if rc == 2 or not os.path.isfile(out_path):
        return rep.row("r3", title, "FAIL", ["check-change-text exit %d" % rc] + tail(out + err, 6))
    rep_t = open(out_path, encoding="utf-8", errors="replace").read()
    tot = re.search(r"^Totals: FOUND (\d+) · NOT FOUND (\d+) · UNCHECKED (\d+)", rep_t, re.M)
    lines = ["info: FOUND %s, NOT FOUND %s, UNCHECKED %s" % tot.groups()] if tot else []
    words = re.findall(r"word pattern: (\d+) hit lines", rep_t)
    if words:
        lines.append("info: word check (a prompt, never the verdict): %s hit lines" % "+".join(words))
    listed = []
    nf = rep_t.split("## NOT FOUND / UNCHECKED list", 1)
    if len(nf) == 2:
        for l in nf[1].splitlines()[1:]:
            if l.startswith("## "):
                break
            if l.strip() and l.strip() != "(none)":
                # the text's own path, cut as a literal: a path holding a space is cut whole
                listed.append(l[len(text_path) + 2:] if l.startswith(text_path + ": ") else l)
    failing = [l for l in listed if r3_class(l) in R3_FAIL_CLASSES]
    if failing and (no_fail or not ids):
        why = no_fail or "the ids were read at the head, not at the merge, so an id the branch deleted reads NOT FOUND"
        return rep.row("r3", title + " (a NOT FOUND id of a checked class, read where a FAIL is not safe: the reader)",
                       "JUDGE", lines + ["not a FAIL: " + why] + listed)
    if failing:
        return rep.row("r3", title + " (a NOT FOUND id of a checked class: fix the reference or drop it)", "FAIL",
                       lines + listed)
    if rc == 1 or listed:
        return rep.row("r3", title + " (a NOT FOUND may be a form: the reader)", "JUDGE", lines + listed)
    return rep.row("r3", title, "PASS", lines)


# The NOT FOUND classes that FAIL row r3: the residual count over the stored reports (text-forms commit 1) found no
# false hit in them. Every other class stays JUDGE until its pattern is fixed: a path, a path:line, a hash, a ruling
# id, a git ref (a pruned branch, or a clone with no origin/main, reads NOT FOUND); a quoted or backticked string
# stays JUDGE whatever a count says, and so does UNCHECKED.
R3_FAIL_CLASSES = frozenset({"owed", "future"})


def r3_class(line):
    """The class of one NOT FOUND / UNCHECKED line of check-change-text's list (its text path already cut)."""
    m = re.match(r"(NOT FOUND|UNCHECKED) (literal \((?:backtick|quote)\)|\w+) (\S+)", line)
    if not m or m.group(1) != "NOT FOUND":
        return "unchecked"
    kind, shown = m.group(2), m.group(3)
    if kind == "path" and re.search(r":\d+(?:-\d+)?$", shown):
        return "path:line"
    return "literal" if kind.startswith("literal") else kind


def scan(rep, scanner_tree, raw, args, a, repo):
    """Runs the scanner; -> (rc, matches as dicts) or (rc, None) on an input error."""
    script = tool(scanner_tree, "scripts/check-disclosure.py") or os.path.join(HERE, "check-disclosure.py")
    out_path = os.path.join(raw, "scan-%d.txt" % len(os.listdir(raw)))
    cmd = ["python3", "-I", script, "--out", out_path, "--config-repo", repo] + args
    if is_public(a):
        cmd.append("--public")
    rc, out, err = run(cmd)
    if rc == 2:
        return 2, None, ["the scanner refused its input (exit 2):"] + tail(out + err, 4)
    if not os.path.isfile(out_path):
        # A crash, not an input error; its exit to the caller stays 2 (the hook's refuse-or-pass is unchanged).
        return 2, None, ["the scanner crashed (exit %d, no report):" % rc] + tail(out + err, 6)
    body = open(out_path, encoding="utf-8", errors="replace").read()
    ms = [l for l in body.splitlines() if l.startswith("M ")]
    ks = [l for l in body.splitlines() if l.startswith("K ")]
    hdr = [l[2:] for l in body.splitlines() if l.startswith("# ") and ("private list" in l or "NOTICE" in l
                                                                        or "exempt" in l or "classes:" in l)]
    matches = []
    k_iter = iter(ks)
    for l in ms:
        head, _, rest = l.partition(" | ")
        parts = head.split(" ", 7)
        verdict, mark, cls, rule, h12, place = parts[1], parts[2], parts[3], parts[4], parts[5], parts[6] + (
            " " + parts[7] if len(parts) > 7 else "")
        m = {"verdict": verdict, "real": mark == "real", "class": cls, "rule": rule, "place": place, "detail": rest}
        if verdict != "ok":
            k = next(k_iter).split(" ", 4)
            m["hash"], m["key"] = k[3], k[4]
        matches.append(m)
    return rc, matches, hdr


def scan_line(m, public):
    detail = m["detail"] if not public else m["detail"].split(" | ")[0]
    return "%s %s sha256 %s | %s" % (m["class"], m["place"], m["hash"][:12], detail)


# ---------------------------------------------------------------- answered stops and waivers

def answered_name(branch):
    return "docs/decisions/answered/%s.tsv" % branch.replace("/", "-")


def parse_answered(text):
    """-> ([(class, place, hash, ruling)], [malformed line])"""
    good, bad = [], []
    for n, l in enumerate(text.splitlines(), 1):
        if not l.strip() or l.startswith("#"):
            continue
        f = l.split("\t")
        if len(f) != 4 or not re.fullmatch(r"[0-9a-f]{64}", f[2]) or not RR_ID.fullmatch(f[3]):
            bad.append("line %d is not class<TAB>place<TAB>sha256<TAB>ruling id" % n)
            continue
        good.append(tuple(f))
    return good, bad


def tracked_answered(tree, base_tip, branch):
    """-> (lines in the merge, lines the range adds (not on the base), problems)."""
    if not branch:
        return [], [], []
    rel = answered_name(branch)
    p = os.path.join(tree, rel)
    if not os.path.isfile(p):
        return [], [], []
    now, bad = parse_answered(open(p, encoding="utf-8", errors="replace").read())
    old = []
    if base_tip:
        rc, out, _ = git(tree, "show", "%s:%s" % (base_tip, rel))
        if rc == 0:
            old, _ = parse_answered(out.decode("utf-8", "replace"))
    added = [x for x in now if x not in old]
    probs = ["stop: %s %s" % (rel, b) for b in bad]
    for c, place, h, rid in now:
        if not ledger_has_row(tree, rid):
            probs.append("stop: %s: %s names %s, which has no ledger row in the merge" % (rel, place, rid))
    return now, added, probs


def answered_keys(lines, tree):
    """{(class, key, hash): ruling id} for each tracked answered line whose ruling has its row. A place is also
    keyed by its sha256, the form public mode prints for a path a class matches."""
    out = {}
    for c, p, h, rid in lines:
        if ledger_has_row(tree, rid):
            out[(c, p, h)] = rid
            out[(c, "path-sha256:" + sha256_bytes(p.encode("utf-8", "surrogateescape")), h)] = rid
    return out


def local_answered(out_dir, tree):
    """answered.txt beside the reports: `<report sha256> <ruling id>` -> {(class, key, hash): (rid, report sha)}.
    The id must be a ruling id with its row in the merge, or the line answers nothing."""
    path = os.path.join(out_dir, "answered.txt")
    keys, problems = {}, []
    if not os.path.isfile(path):
        return keys, problems, False
    by_hash = {}
    for f in sorted(os.listdir(out_dir)):
        if f.endswith(".txt") and f != "answered.txt":
            try:
                by_hash[sha256_file(os.path.join(out_dir, f))] = os.path.join(out_dir, f)
            except OSError:
                pass
    for l in open(path, encoding="utf-8", errors="replace").read().splitlines():
        f = l.split()
        if not f or l.startswith("#"):
            continue
        if len(f) < 2 or not re.fullmatch(r"[0-9a-f]{64}", f[0]) or not RR_ID.fullmatch(f[1]):
            problems.append("answered.txt: a line that is not `<report sha256> <ruling id>`")
            continue
        if not ledger_has_row(tree, f[1]):
            problems.append("answered.txt: %s has no ledger row in the merge" % f[1])
            continue
        rp = by_hash.get(f[0])
        if not rp:
            problems.append("answered.txt: report %s is not beside it" % f[0][:12])
            continue
        body = open(rp, encoding="utf-8", errors="replace").read()
        for kl in body.split("## Stop keys", 1)[1].splitlines()[1:] if "## Stop keys" in body else []:
            if not kl.startswith("K\t"):
                break
            _, c, key, h = kl.split("\t", 3)
            keys[(c, key, h)] = (f[1], f[0])
    return keys, problems, True


# ---------------------------------------------------------------- evidence.mjs grammar (the merge's own)

NODE_EVAL = (
    "const m = await import(process.argv[1]);"
    "const { readFileSync } = await import('node:fs');"
    "const q = JSON.parse(readFileSync(0, 'utf8'));"
    "const rt = (q.trailers || []).map((l) => m.readTrailer(l));"
    "console.log(JSON.stringify({ problems: rt.map((t) => t.problem ?? null), how: rt.map((t) => t.how ?? null),"
    " fn: (q.lines || []).map((l) => { const f = l.match(m.FN_LINE); return f ? f[1] : null; }),"
    " attr: (q.lines || []).map((l) => m.TEST_ATTR.test(l)) }));"
)


class Grammar:
    """evidence.mjs's own readTrailer, TEST_ATTR and FN_LINE, applied by node itself (its regex dialect, never a
    translation): touched's reading of a trailer, and which lines open a fn or carry a test attribute."""

    def __init__(self, url):
        self.url = url

    def eval(self, trailers=(), lines=()):
        rc, out, err = run(["node", "--input-type=module", "-e", NODE_EVAL, self.url],
                           inp=json.dumps({"trailers": list(trailers), "lines": list(lines)}).encode())
        if rc != 0:
            raise RuntimeError("evidence.mjs's grammar could not be applied: " + " ".join(tail(err, 2)))
        return json.loads(out)


def evidence_grammar(tree):
    """-> (Grammar, None) or (None, why): the merge's own evidence.mjs, which must export readTrailer, TEST_ATTR
    and FN_LINE."""
    ev = tool(tree, "tools/evidence/evidence.mjs")
    if not ev:
        return None, "no tools/evidence/evidence.mjs in the merge"
    if shutil.which("node") is None:
        return None, "no node on this host"
    g = Grammar("file://" + os.path.abspath(ev))
    try:
        g.eval(["Re-verified: X y — mechanical: z"], ["fn a_b() {}"])
    except (RuntimeError, ValueError) as e:
        return None, "evidence.mjs exports no readTrailer/TEST_ATTR/FN_LINE: %s" % e
    return g, None


# ---------------------------------------------------------------- local-only rows

def run_stores(repo):
    rc, out, _ = git(repo, "worktree", "list", "--porcelain")
    dirs = [l[len("worktree "):] for l in out.decode(errors="replace").splitlines() if l.startswith("worktree ")]
    return [os.path.join(d, ".panoptest", "runs") for d in dirs]


def find_run(repo, run_id):
    for d in run_stores(repo):
        p = os.path.join(d, run_id, "meta.json")
        if os.path.isfile(p):
            try:
                return json.load(open(p)), os.path.join(d, run_id)
            except (OSError, ValueError):
                return {"_unreadable": True}, None
    return None, None


def row_run_heads(rep, repo, text, a, cited_commit=None):
    title = "each cited run's meta.json head and dirty flag"
    if is_public(a):
        return rep.row("r13", title, "N/A", ["local-only row"])
    ids = sorted(set(RUN_ID.findall(text)))
    if not ids:
        return rep.row("r13", title, "N/A", ["no run id cited"])
    lines, missing = [], []
    for i in ids:
        m, _ = find_run(repo, i)
        if m is None or m.get("_unreadable"):
            missing.append("stop: run %s: no readable meta.json in any worktree's run store" % i)
            continue
        g = (m.get("context") or {}).get("git") or {}
        head = g.get("head", "?")
        rel = ""
        if cited_commit and head != "?":
            rel = " = the commit" if head == cited_commit else (
                " (same tree as the commit)" if git(repo, "rev-parse", head + "^{tree}")[1] ==
                git(repo, "rev-parse", cited_commit + "^{tree}")[1] else " (not the commit)")
        lines.append("run %s: head %s%s, dirty %s, verdict %s" % (i, head, rel, g.get("dirty"),
                                                                 (m.get("verdict") or {}).get("kind")))
    if missing:
        return rep.row("r13", title, "FAIL", missing + lines)
    return rep.row("r13", title + " (a re-proof or not: the reader)", "JUDGE", lines)


def census_files(path):
    t = open(path, encoding="utf-8", errors="replace").read()
    sec = t.split("## 3.", 1)[1].split("\n## ", 1)[0] if "## 3." in t else ""
    files = []
    for l in sec.splitlines():
        cells = [c.strip() for c in l.strip().strip("|").split("|")]
        if len(cells) >= 2 and "/" in cells[1] and not cells[1].startswith("-"):
            files.append(cells[1])
    return files


def row_census(rep, repo, changed, a):
    title = "census FLAG: a file the census lists changes"
    if is_public(a):
        return rep.row("r10", title, "N/A", ["local-only row"])
    path = git(repo, "config", "--get", "proxenos.checks.census")[1].decode().strip()
    if not path or not os.path.isfile(path):
        return rep.row("r10", title, "SKIPPED", ["no census (git config proxenos.checks.census)"])
    want = git(repo, "config", "--get", "proxenos.checks.census.sha256")[1].decode().strip()
    if want and sha256_file(path) != want:
        return rep.row("r10", title, "SKIPPED", ["the census's sha256 is not the one its git config key names"])
    files = census_files(path)
    if not files:
        return rep.row("r10", title, "SKIPPED", ["the census lists no file: the parse needs a reader"])
    hit = [f for f in changed if f in files]
    if hit:
        return rep.row("r10", title, "FAIL", ["stop: FLAG %s" % f for f in hit])
    return rep.row("r10", title, "PASS", ["info: %d listed files" % len(files)])


def row_accepted(rep, text_bytes, accepted_copy, a):
    title = "diff against the last accepted text"
    if is_public(a):
        return rep.row("r15", title, "N/A", ["local-only row"])
    if not accepted_copy:
        return rep.row("r15", title, "N/A", ["no --accepted-copy given"])
    old = open(accepted_copy, "rb").read()
    if old == text_bytes:
        return rep.row("r15", title, "PASS", ["equal to %s (sha256 %s)" % (os.path.basename(accepted_copy),
                                                                           sha256_bytes(old))])
    d = list(difflib.unified_diff(old.decode(errors="replace").splitlines(),
                                  text_bytes.decode(errors="replace").splitlines(), "accepted", "now", lineterm="", n=0))
    return rep.row("r15", title + " (what it says: the reader)", "JUDGE",
                   ["info: accepted copy %s sha256 %s" % (os.path.basename(accepted_copy), sha256_bytes(old))] + d)


def row_trailer_check(rep, repo, sha, base_tip, grammar, a, store_repo=None):
    """Each Re-verified trailer of the commit as touched reads it (evidence.mjs's readTrailer), then each
    splice trailer's sha and runs."""
    title = "each Re-verified trailer: touched's grammar, its sha and its runs (%s)" % sha[:12]
    rc, out, _ = git(repo, "log", "-1", "--format=%B", sha)
    trs = [l.strip() for l in out.decode(errors="replace").splitlines() if l.strip().startswith("Re-verified:")]
    if not trs:
        return rep.row("r12", title, "N/A", ["no Re-verified trailer"])
    if grammar is None:
        return rep.row("r12", title, "SKIPPED", ["the grammar could not be read from evidence.mjs"])
    stops, judges = [], []
    try:
        ev = grammar.eval(trailers=trs)
        problems, hows = ev["problems"], ev["how"]
    except (RuntimeError, ValueError, KeyError) as e:
        return rep.row("r12", title, "SKIPPED", [str(e)])
    for t, prob, how in zip(trs, problems, hows):
        # readTrailer's own how: a split here could read a pin token '—' as the separator and skip the checks below
        how = how or ""
        name = t.partition(" — ")[0].strip()[:80]
        if prob:
            stops.append("stop: %s: touched will not honour this trailer: %s" % (name, prob))
            continue
        if not how.startswith("splice "):
            continue
        # readTrailer refuses a splice how that does not end in ` at <sha>` (prob above), so this always matches
        at_sha = re.search(r" at ([0-9a-f]{7,40})$", how).group(1)
        rc, o, _ = git(repo, "rev-parse", "-q", "--verify", at_sha + "^{commit}")
        if rc != 0:
            stops.append("stop: %s: at %s does not resolve" % (name, at_sha))
            continue
        at = o.decode().strip()
        if git(repo, "merge-base", "--is-ancestor", at, sha)[0] != 0:
            stops.append("stop: %s: %s is not an ancestor of %s" % (name, at[:12], sha[:12]))
        if base_tip and git(repo, "merge-base", "--is-ancestor", at, base_tip)[0] == 0:
            stops.append("stop: %s: %s is already on the base" % (name, at[:12]))
        if not is_public(a):
            for i in sorted(set(RUN_ID.findall(t))):
                meta, _ = find_run(store_repo or repo, i)
                head = (((meta or {}).get("context") or {}).get("git") or {}).get("head")
                if head != at:
                    stops.append("stop: %s: run %s head %s, not %s" % (name, i, head or "(no meta.json)", at[:12]))
        rc, o, _ = git(repo, "diff", "--name-only", "--no-renames", "-z", at, sha)
        # assembled, as the fixture literals are, so this file holds no line its own scan stops on
        kept = ("docs/", "." + "claude/")
        outside = [p for p in o.decode(errors="replace").split("\0") if p and not p.startswith(kept)]
        if outside:
            judges.append("%s: paths outside %s differ between %s and %s: %s" % (name, " and ".join(kept), at[:12],
                                                                                 sha[:12], ", ".join(outside)))
    if stops:
        return rep.row("r12", title, "FAIL", stops + judges)
    if judges:
        return rep.row("r12", title, "JUDGE", judges)
    return rep.row("r12", title, "PASS", ["%d trailer(s)" % len(trs)])


# ---------------------------------------------------------------- stages

def stage_staged(a):
    repo = os.path.abspath(a.repo)
    rep = Report("staged", is_public(a))
    out_dir = a.out_dir or default_out_dir(repo, rep.public)
    # A branch with no commit yet (git switch --orphan, a fresh repository) is not a crash: it is judged against the
    # empty tree, everything staged scanned.
    unborn = git(repo, "rev-parse", "-q", "--verify", "HEAD^{commit}")[0] != 0
    head = git_out(repo, "hash-object", "-t", "tree", "/dev/null") if unborn else git_out(repo, "rev-parse", "HEAD")
    gitdir = git_out(repo, "rev-parse", "--absolute-git-dir")
    if os.path.exists(os.path.join(gitdir, "MERGE_HEAD")):
        rep.header.append("head %s; a merge is in progress" % head)
        rep.row("rG", "merge in progress: judged at its commit", "N/A",
                ["a merge in progress is NOT scanned here; the range stage judges the merge commit's own lines"])
        return finish(rep, out_dir, head, None)
    raw = tempfile.mkdtemp(prefix="checks-raw-")
    msg = msg_file = open(a.msg, "rb").read()
    # `commit -v` (and commit.verbose) puts the whole diff below git's scissors line and its own cut-line comment,
    # and git stores nothing below them once the message was edited: the scans read only what is above, or a
    # removed leak would refuse its own fix. Measured (git 2.54.0): git sets GIT_EDITOR to ":" in the hook when the
    # message is not edited (-m, -F), and then stores the text below a scissors line whole, its comment included;
    # outside git's hook (no GIT_INDEX_FILE) nothing says the message will be edited. Either way: no cut.
    # A stated limit: on an edited message with default cleanup, text typed below a hand-made scissors line and
    # git's comment is stored and not read here; the range stage's disclosure scan (r4) reads the stored message
    # whole. Measured (git 2.54.0): when an editor runs, git does not set GIT_EDITOR for the hook (it is unset under
    # core.editor, VISUAL or EDITOR, or the committer's own value), so only ":" means not edited.
    msg_path = os.path.abspath(a.msg)
    edited = bool(os.environ.get("GIT_INDEX_FILE")) and os.environ.get("GIT_EDITOR") != ":"
    cut_at = SCISSORS + b"\n" + CUT_COMMENT
    cut = msg.split(cut_at, 1) if msg.startswith(cut_at) else msg.split(b"\n" + cut_at, 1)
    # An edited message under git's default cleanup loses its comment lines (the template lists the staged paths):
    # git publishes none of them, so they are not scanned. A stated limit: git commit --cleanup=verbatim or
    # =whitespace on the command line keeps them, and the hook cannot see that flag; the range stage's r4 reads the
    # stored message.
    cleanup = git(repo, "config", "--get", "commit.cleanup")[1].decode().strip()
    # core.commentChar and core.commentString are one setting to git, the last one set wins
    cvals = [l.split(" ", 1)[-1] for l in git(repo, "config", "--get-regexp", r"^core\.comment(char|string)$")[1]
             .decode(errors="replace").splitlines() if l.strip()]
    cchar = (cvals[-1] if cvals else "") or "#"
    strip = edited and cleanup in ("", "default", "strip") and cchar != "auto"
    if (len(cut) == 2 and edited) or strip:
        if len(cut) == 2 and edited:
            msg = cut[0] + (b"\n" if cut[0] else b"")
        if strip:
            # git's lines end at LF only: a lone CR does not start a line, so `x\r# y` is kept whole
            msg = b"".join(l for l in re.split(b"(?<=\n)", msg) if not l.startswith(cchar.encode()))
        os.makedirs(os.path.join(raw, "msg"))
        msg_path = os.path.join(raw, "msg", os.path.basename(a.msg))
        open(msg_path, "wb").write(msg)
    msg_text = msg.decode(errors="replace")
    ie = index_env()
    # Explicit prefixes: a committer's diff.noprefix (or mnemonicPrefix) would give a patch `git apply -p1` and
    # check-change-text.py misread. Explicit context: under diff.context=0 a hunk matches beside a line the base
    # changed, and a drifted patch would apply on the merge.
    rc, patch, _ = git(repo, "diff", "--cached", "--no-color", "--no-ext-diff", "--binary", "--unified=3",
                       "--src-prefix=a/", "--dst-prefix=b/", env_extra=ie)
    patch_path = os.path.join(raw, "staged.patch")
    open(patch_path, "wb").write(patch)
    rep.header.append("head %s; message %s sha256 %s; staged diff sha256 %s" % (
        "none (no commit yet: the empty tree %s)" % head if unborn else head, os.path.basename(a.msg),
        sha256_bytes(msg_file), sha256_bytes(patch)))
    rep.header.append("scan lines marked advisory stop nothing at a commit; a real hit is fixed before committing")
    row_overrides(rep, a)
    base, why = resolve_base(repo, a)
    trial = Trial(repo, remote_url(repo, a.remote_url), base, why, a.keep, a.local_base)
    real = 0
    try:
        if unborn:
            # A patch that does not apply leaves the repository empty: r2 and the change-text row, which need the
            # patch, are SKIPPED; the address row and the scan still run, there. A failed git init leaves none.
            ok = trial.unborn(rep, patch)
            tree = trial.dir
            if ok:
                where = "the empty tree with the staged patch (no commit yet)"
            elif os.path.isdir(os.path.join(tree, ".git")):
                where = "an empty tree (no commit yet): the staged patch did not apply to it"
            else:
                where = "no tree (no commit yet): git init failed (row rM)"
            rep.header.append("judged on %s" % where)
        else:
            ok = trial.build(rep, head, patch)
            tree, where = trial.dir, "the merge"
            if not ok:
                if trial.fallback(head, patch):
                    where = "the head with the staged patch (no merge)"
                else:
                    tree = os.path.join(raw, "empty-tree")
                    run(["git", "init", "-q", "--template=", tree], isolate=True)
                    where = "an empty tree (neither the merge nor the head with the patch could be made)"
                rep.header.append("judged on %s" % where)
        if is_public(a):
            rep.row("r1", "message and staged diff equal their approved sha256", "N/A", ["local-only row"])
        elif not (a.approved_msg_sha256 or a.approved_diff_sha256):
            rep.row("r1", "message and staged diff equal their approved sha256", "N/A", ["no approved hash given"])
        else:
            hl, v = [], "PASS"
            if a.approved_msg_sha256 and sha256_bytes(msg_file) != a.approved_msg_sha256:
                v = "FAIL"
                hl.append("message sha256 %s, approved %s" % (sha256_bytes(msg_file), a.approved_msg_sha256))
            if a.approved_diff_sha256 and sha256_bytes(patch) != a.approved_diff_sha256:
                v = "FAIL"
                hl.append("staged diff sha256 %s, approved %s" % (sha256_bytes(patch), a.approved_diff_sha256))
            rep.row("r1", "message and staged diff equal their approved sha256", v, hl)
        changed = [p for p in git(repo, "diff", "--cached", "--name-only", "--no-renames", "-z", env_extra=ie)[1]
                   .decode("utf-8", "surrogateescape").split("\0") if p]
        if ok:
            row_hook(rep, trial.dir, os.path.abspath(a.msg), "the message file")
        else:
            rep.row("r2", "commit-msg hook", "SKIPPED", ["no merge to run it from (row rM)"])
        addr_ok = row_address_diff(rep, tree if tool(tree, "scripts/check-private-addresses.py") else repo,
                                   diff_u0(repo, "--cached", env_extra=ie), "staged, on " + where, raw)
        if unborn:
            rep.row("r3", "change text: quoted strings, hashes, paths and ids exist where the text says", "SKIPPED",
                    ["no commit yet (an unborn HEAD): no commit to resolve the change text against"])
        else:
            mt = trial.merge_tree() if ok else None
            row_factcheck(rep, tree, raw, repo, "HEAD", msg_path, patch_path, trial.merge_base(head) if ok else None,
                          (trial.dir, mt) if mt else None, trial.no_fail())
        scan_args = ["--repo", repo, "--tree", tree, "--staged", "--message", msg_path]
        if ie:
            scan_args += ["--index-file", ie["GIT_INDEX_FILE"]]
        if addr_ok:
            scan_args.append("--address-ok")
        rc, matches, info = scan(rep, tree, raw, scan_args, a, repo)
        title = "disclosure scan (on %s): real hits refuse, every other line is advisory" % where
        if matches is None:
            rep.row("r4", title, "FAIL", info)
            return finish(rep, out_dir, head, raw, input_error=True)
        now, _, probs = tracked_answered(tree, trial.base_tip, current_branch(repo))
        answered = answered_keys(now, tree)
        lines = ["info: " + i for i in info]
        for m in matches:
            if m["verdict"] == "ok":
                continue
            key = (m["class"], m["key"], m["hash"])
            if key in answered:
                lines.append("info: answered by %s: %s" % (answered[key], scan_line(m, rep.public)))
            elif m["real"]:
                real += 1
                lines.append("real hit: fix before committing: " + scan_line(m, rep.public))
            else:
                lines.append("advisory: " + scan_line(m, rep.public))
        lines += probs
        rep.row("r4", title, "FAIL" if real or probs else "PASS", lines)
        # The full sha256 and the key an answered-stop line names (docs/decisions/answered/README.md).
        rep.sections.append(("Stop keys (class, place, sha256 of the line: what an answered-stop line names)",
                             ["K\t%s\t%s\t%s" % (m["class"], m["key"], m["hash"]) for m in matches
                              if m["verdict"] != "ok"]))
        if ok:
            row_trailer_rows(rep, msg_text, trial.dir, "the message")
            row_ledger_form(rep, trial.dir, ledger_diff(repo, "--cached", env_extra=ie), "staged diff")
        else:
            rep.row("r6", "Ruling: trailer rows", "SKIPPED", ["no merge to read the ledger from"])
            rep.row("rL", "ledger rows the staged diff adds", "SKIPPED", ["no merge to read the ledger from"])
        row_body_ids(rep, msg_text, "the message")
        run_lint = a.lint == "always" or (a.lint == "auto" and any(LINT_AUTO.match(p) for p in changed))
        if not run_lint:
            rep.row("r8", "tracker lint on the merge + staged patch", "N/A",
                    ["--lint never" if a.lint == "never" else "no staged path the lint reads (auto)"])
        elif ok:
            node_row(rep, "r8", "tracker lint on the merge + staged patch", trial.dir,
                     ["tools/tracker/tracker.mjs", "lint"])
        else:
            rep.row("r8", "tracker lint", "SKIPPED", ["no merge (row rM)"])
        row_census(rep, repo, changed, a)
        row_run_heads(rep, repo, msg_text, a)
        row_accepted(rep, msg_file, a.accepted_copy, a)
        row_body_length(rep, msg_text)
        return finish(rep, out_dir, head, raw, real_hits=real)
    finally:
        trial.close()
        shutil.rmtree(raw, ignore_errors=True)


def diff_u0(repo, *revs, env_extra=None):
    # As the pre-push hook makes it for check-private-addresses.py --diff: -M, and --full-index, since the address
    # check reads a binary section's blobs by the ids on its `index` line.
    return git(repo, "diff", "-U0", "-M", "--full-index", "--no-color", "--no-ext-diff", "--no-textconv",
               "--src-prefix=a/", "--dst-prefix=b/", *revs, env_extra=env_extra)[1]


def merge_added_diff(repo, c, parents):
    """A merge's own added lines (its combined diff marks them added against every parent), as a -U0 diff the
    address check reads: one `diff --git` header per file, the combined diff's own `+++` line, one hunk per line;
    then, for a binary file that differs from every parent, its binary section against the first parent."""
    n = len(parents)
    cc = git(repo, "show", "--cc", "--format=", "--no-color", "--no-ext-diff", "--no-textconv", "--unified=0",
             "--src-prefix=a/", "--dst-prefix=b/", c)[1]
    out, plus, in_hunk, ln = [], None, False, 0
    for line in cc.split(b"\n"):
        if line.startswith(b"diff --cc "):
            plus, in_hunk = None, False
        elif not in_hunk and line.startswith(b"+++ "):
            plus = line
            out += [b"diff --git a/merge b/merge", plus]
        elif line.startswith(b"@" * (n + 1)):
            m = re.match(rb"@+ (?:-\S+ )+\+(\d+)", line)
            ln, in_hunk = (int(m.group(1)) if m else 0), True
        elif in_hunk:
            if plus is not None and line[:n] == b"+" * n:
                out += [b"@@ -0,0 +%d @@" % ln, b"+" + line[n:]]
            if b"-" not in line[:n]:
                ln += 1
    text = b"\n".join(out) + b"\n" if out else b""
    sets = [set(git(repo, "diff", "--name-only", "-z", "--no-renames", p, c)[1].split(b"\0")) - {b""}
            for p in parents]
    for path in sorted(set.intersection(*sets)):  # git() reads every pathspec literally
        ns = git(repo, "diff", "--numstat", "-z", "--no-renames", parents[0], c, "--",
                 path.decode("utf-8", "surrogateescape"))[1]
        if ns.startswith(b"-\t-\t"):
            text += diff_u0(repo, parents[0], c, "--", path.decode("utf-8", "surrogateescape"))
    return text


def node_row(rep, rid, title, tree, args, ok_rcs=(0,)):
    if not os.path.isfile(os.path.join(tree, args[0])):
        return rep.row(rid, title, "SKIPPED", ["%s absent in the merge" % args[0]])
    if shutil.which("node") is None:
        return rep.row(rid, title, "SKIPPED", ["no node on this host"])
    rc, out, err = run(["node"] + args, cwd=tree)
    if rc not in ok_rcs:
        return rep.row(rid, title, "FAIL", ["exit %d" % rc] + tail(out + err, 15))
    return rep.row(rid, title, "PASS", tail(out, 1))


def approved_paths(patch_file):
    """The paths a patch changes, each once, as git's own patch parser reads them (quoted, spaced or renamed
    names alike): a rename keeps both names, an edit gives one. -> (paths, git's own error lines): no paths when
    git reads none from it, and the lines say why when git refused it."""
    # In an empty directory that no repository holds: inside one, git apply drops every path outside the caller's
    # subdirectory, and the list comes back short.
    d = tempfile.mkdtemp(prefix="checks-apply-")
    try:
        rc, out, err = run(["git", "apply", "--numstat", "-z", os.path.abspath(patch_file)], cwd=d,
                         env_extra={"GIT_CEILING_DIRECTORIES": os.path.dirname(d)})
    finally:
        shutil.rmtree(d, ignore_errors=True)
    if rc != 0:
        return [], ["git: " + l for l in tail(err, 4)]
    only, f, i = [], out.split(b"\0"), 0
    while i < len(f):
        parts = f[i].split(b"\t", 2)
        if len(parts) < 3:
            i += 1
            continue
        names, i = ([parts[2]], i + 1) if parts[2] else (f[i + 1:i + 3], i + 3)
        for raw in names:
            p = raw.decode("utf-8", "surrogateescape")
            if p and p not in only:
                only.append(p)
    return only, []


def stage_commit(a):
    repo = os.path.abspath(a.repo)
    rep = Report("commit", is_public(a))
    out_dir = a.out_dir or default_out_dir(repo, rep.public)
    raw = tempfile.mkdtemp(prefix="checks-raw-")
    sha = git_out(repo, "rev-parse", (a.sha or "HEAD") + "^{commit}")
    parents = git_out(repo, "log", "-1", "--format=%P", sha).split()
    rc, msg, _ = git(repo, "log", "-1", "--format=%B", sha)
    msg_path = os.path.join(raw, "stored-message.txt")
    open(msg_path, "wb").write(msg)
    rep.header.append("commit %s; parents %s" % (sha, " ".join(parents)))
    row_overrides(rep, a)
    base, why = resolve_base(repo, a)
    trial = Trial(repo, remote_url(repo, a.remote_url), base, why, a.keep)
    try:
        verify = os.path.join(HERE, "check-commit.sh")
        vargs = ["bash", verify, "-C", repo, sha]
        if len(parents) == 1:
            vargs += ["--parent", parents[0]]
        elif len(parents) == 2:
            vargs += ["--parents", parents[0], parents[1]]
        # The commit's own parent is always its ancestor, so it proves nothing about an amend. Without
        # --prior-head, HEAD's reflog names the head the commit replaced, when the commit is HEAD and git commit
        # made it; otherwise the not-an-amend check is not made.
        prior = a.prior_head
        if not prior and not a.sha and git(repo, "reflog", "-1", "--format=%gs", "HEAD")[1].decode(
                errors="replace").startswith("commit"):
            prior = git(repo, "rev-parse", "-q", "--verify", "HEAD@{1}^{commit}")[1].decode().strip()
        vargs += ["--signed"] + (["--no-amend-of", prior] if prior else [])
        rc, out, err = run(vargs)
        open(os.path.join(raw, "verify.txt"), "wb").write(out + err)
        vl = [l for l in out.decode(errors="replace").splitlines() if l.startswith(("PASS", "FAIL", "RESULT"))]
        if not prior:
            vl.append("info: not-an-amend NOT checked: no --prior-head, and HEAD's reflog names no head this commit "
                      "replaced")
        rep.row("r11", "parent, signature and not-an-amend (check-commit.sh)", "PASS" if rc == 0 else "FAIL", vl)
        appr = []
        if a.approved_msg:
            appr += ["--msg", a.approved_msg]
            if a.approved_msg_sha256:
                appr += ["--msg-sha256", a.approved_msg_sha256]
        if a.approved_diff_sha256:
            appr += ["--diff-sha256", a.approved_diff_sha256]
        patch_paths, patch_why = approved_paths(a.approved_patch) if a.approved_patch else ([], [])
        for p in patch_paths:
            appr += ["--only", p]
        for p, h in (a.file or []):
            appr += ["--file", p, h]
        title = "the commit equals what was approved"
        if is_public(a):
            rep.row("r11a", title, "N/A", ["local-only row"])
        elif a.approved_patch and not patch_paths:
            rep.row("r11a", title, "FAIL", ["--approved-patch was given and no path was read from it: nothing compared"]
                    + patch_why)
        elif not appr:
            rep.row("r11a", title, "N/A", ["no approved message, diff, paths or file given: no comparison made"])
        else:
            rc, out, err = run(["bash", verify, "-C", repo, sha] + appr)
            open(os.path.join(raw, "approval.txt"), "wb").write(out + err)
            vl = [l for l in out.decode(errors="replace").splitlines() if l.startswith(("PASS", "FAIL", "RESULT"))]
            rep.row("r11a", title + " (%s)" % " ".join(sorted(set(x for x in appr if x.startswith("--")))),
                    "PASS" if rc == 0 else "FAIL", vl)
        if len(parents) == 2:
            rc, out, err = git(repo, "merge-tree", "--write-tree", parents[0], parents[1])
            mt = out.decode().split("\n", 1)[0].strip()
            ct = git_out(repo, "rev-parse", sha + "^{tree}")
            if rc == 0 and mt == ct:
                rep.row("rMT", "a merge commit's tree equals git merge-tree's", "PASS", ["tree %s" % ct])
            else:
                paths = git(repo, "diff", "--name-only", mt, ct)[1].decode().split() if rc in (0, 1) and mt else []
                rep.row("rMT", "a merge commit's tree equals git merge-tree's (a resolution: the reader)", "JUDGE",
                        ["merge-tree %s (exit %d), commit %s; differ: %s" % (mt[:12] or "?", rc, ct[:12],
                                                                            ", ".join(paths) or "(conflicts)")])
        if trial.build(rep, sha):
            row_hook(rep, trial.dir, msg_path, "the stored message")
            row_ledger_form(rep, trial.dir, ledger_diff(repo, parents[0] if parents else EMPTY_TREE, sha), "commit")
            grammar, gwhy = evidence_grammar(trial.dir)
        else:
            rep.row("r2", "commit-msg hook", "SKIPPED", ["no merge to run it from (row rM)"])
            rep.row("rL", "ledger rows the commit adds", "SKIPPED", ["no merge to read the ledger from"])
            grammar, gwhy = None, "no merge"
        changed = sorted(set(p for p in git_out(repo, "diff-tree", "--no-commit-id", "--name-only", "-r", "-m", "-z",
                                                sha).split("\0") if p))
        row_census(rep, repo, changed, a)
        row_trailer_check(rep, repo, sha, trial.base_tip, grammar, a)
        row_run_heads(rep, repo, msg.decode(errors="replace"), a, sha)
        return finish(rep, out_dir, sha, raw)
    finally:
        trial.close()
        shutil.rmtree(raw, ignore_errors=True)


def test_fns_added(tree, base, head, grammar):
    """[(path, line, fn name)] for each test fn whose `fn` line base..head adds: each .rs file named by
    `--name-only -z` (a path is never parsed out of a diff header), its added line numbers from its own diff, and
    evidence.mjs's TEST_ATTR and FN_LINE applied by node to the head's file."""
    out = []
    names = [n for n in git(tree, "diff", "--name-only", "-z", "--diff-filter=AMRC", base, head)[1].split(b"\0")
             if n.endswith(b".rs")]
    for raw in names:
        p = raw.decode("utf-8", "surrogateescape")
        diff = git(tree, "diff", "-U0", "--no-color", "--no-ext-diff", base, head, "--", p)[1]
        nums = set()
        for l in diff.decode("utf-8", "replace").splitlines():
            h = re.match(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@", l)
            if h:
                start, n = int(h.group(1)), int(h.group(2) or 1)
                nums.update(range(start, start + n))
        rc, body, _ = git(tree, "show", "%s:%s" % (head, p))
        if rc != 0 or not nums:
            continue
        lines = body.decode("utf-8", "replace").split("\n")
        ev = grammar.eval(lines=lines)
        for n in sorted(nums):
            if n - 1 >= len(lines) or not ev["fn"][n - 1]:
                continue
            i, is_test = n - 2, False
            while i >= 0 and (lines[i].strip().startswith(("#[", "//")) or lines[i].strip() in ("", ")]", "]")):
                if ev["attr"][i]:
                    is_test = True
                if lines[i].strip() == "":
                    break
                i -= 1
            if is_test:
                out.append((p, n, ev["fn"][n - 1]))
    return out


def stage_range(a):
    repo = os.path.abspath(a.repo)
    rep = Report("range", is_public(a))
    out_dir = a.out_dir or default_out_dir(repo, rep.public)
    raw = tempfile.mkdtemp(prefix="checks-raw-")
    head = git_out(repo, "rev-parse", (a.head or "HEAD") + "^{commit}")
    rep.header.append("head %s%s" % (head, " (named)" if a.head else " (the worktree's HEAD)"))
    row_overrides(rep, a)
    base, why = resolve_base(repo, a)
    trial = Trial(repo, remote_url(repo, a.remote_url), base, why, a.keep)
    try:
        if not trial.build(rep, head):
            return finish(rep, out_dir, head, raw)
        bt, mb = trial.base_tip, trial.merge_base(head)
        if mb is None:
            rep.row("rB", "the merge base of the head and the base", "FAIL",
                    ["no merge base of the head and the base: the range's changes cannot be read"])
            return finish(rep, out_dir, head, raw)
        # Several (the base holds a commit of the branch, the branch a later one of the base): git names one, and a
        # branch that undoes what another of them did reads from that one as no change.
        several = git_out(trial.dir, "merge-base", "--all", head, bt).split()
        if len(several) > 1:
            rep.row("rB", "the merge base of the head and the base", "FAIL",
                    ["%d merge bases of the head and the base (%s): the range's changes cannot be read from one of "
                     "them; merge the base into the branch first" % (len(several), ", ".join(b[:12] for b in several))])
            return finish(rep, out_dir, head, raw)
        commits = [c for c in git_out(trial.dir, "rev-list", "--reverse", head, "^" + bt).splitlines() if c]
        # The answered file is the branch's: named, CI's, or the repo's current branch when its tip is the head.
        cb = current_branch(repo)
        branch = a.branch or os.environ.get("GITHUB_HEAD_REF") or (
            cb if cb and git_out(repo, "rev-parse", "HEAD") == head else "")
        rep.header.append("%d commit(s) in %s..head; changes read from the merge base %s; answered file %s" % (
            len(commits), bt[:12], mb[:12], answered_name(branch) if branch else "(no branch named: none read)"))
        # Both names of a renamed file, and each name as it is: a file moved away or quoted by git is still seen.
        changed = sorted(set(p for p in git_out(trial.dir, "diff", "--name-only", "--no-renames", "-z", mb,
                                                head).split("\0") if p))
        selfc = [p for p in changed if SELF_CHANGE.match(p)]
        if selfc:
            rep.row("rX", "self-change: the range changes the checks the merge runs (tier judged again)", "JUDGE", selfc)
        else:
            rep.row("rX", "self-change: the range changes the checks the merge runs", "PASS")
        unsigned = [c[:12] + ": signature status " + git_out(trial.dir, "log", "-1", "--format=%G?", c)
                    for c in commits if git_out(trial.dir, "log", "-1", "--format=%G?", c) != "G"]
        if not commits:
            rep.row("rS", "every commit in the range is signed", "N/A", ["empty range"])
        else:
            rep.row("rS", "every commit in the range is signed (%G? = G)", "FAIL" if unsigned else "PASS",
                    unsigned or ["%d commit(s)" % len(commits)])
        hook_bad, hook_skip, id_lines = [], [], []
        hook = tool(trial.dir, ".githooks/commit-msg")
        msgs = {}
        for c in commits:
            m = git(trial.dir, "log", "-1", "--format=%B", c)[1]
            msgs[c] = m.decode(errors="replace")
            mp = os.path.join(raw, "msg-%s.txt" % c[:12])
            open(mp, "wb").write(m)
            if hook and len(git_out(trial.dir, "log", "-1", "--format=%P", c).split()) == 1:
                rc, out, err = run(["bash", hook, mp], cwd=trial.dir)
                if rc != 0:
                    hook_bad.append("%s: %s" % (c[:12], " / ".join(tail(out + err, 3))))
                elif b"kip" in out + err:
                    hook_skip.append("%s: the hook skipped a rule" % c[:12])
            tids = set(ruling_trailer_ids(msgs[c]))
            for i in sorted(set(RR_ID.findall(message_body(msgs[c], parse_trailers(m)))) - tids):
                id_lines.append("%s: %s named in the body with no Ruling: trailer" % (c[:12], i))
        if not hook and commits:
            rep.row("r2", "commit-msg hook (the merge's) on each stored message", "SKIPPED", ["no hook in the merge"])
        elif hook_bad:
            rep.row("r2", "commit-msg hook (the merge's) on each stored message", "FAIL", hook_bad)
        elif hook_skip:
            rep.row("r2", "commit-msg hook (the merge's) on each stored message", "SKIPPED", hook_skip)
        elif commits:
            rep.row("r2", "commit-msg hook (the merge's) on each stored message", "PASS")
        if id_lines:
            rep.row("r7", "body-named ruling ids have a Ruling: trailer", "JUDGE", id_lines)
        elif commits:
            rep.row("r7", "body-named ruling ids have a Ruling: trailer", "PASS")
        # Each commit's own added lines, not the net diff: an address one commit adds and a later one removes is
        # still published in the history the per-commit scan below rules with --address-ok. A merge's own lines are
        # those its combined diff adds against every parent (a line from one side is that side's commit's).
        per_commit = diff_u0(trial.dir, mb, head)
        for c in commits:
            ps = git_out(trial.dir, "log", "-1", "--format=%P", c).split()
            if len(ps) < 2:
                per_commit += diff_u0(trial.dir, ps[0] if ps else EMPTY_TREE, c)
            else:
                per_commit += merge_added_diff(trial.dir, c, ps)
        addr_ok = row_address_diff(rep, trial.dir, per_commit, "each commit in the range", raw)
        stop_keys = []
        if commits:
            sargs = ["--repo", trial.dir, "--tree", trial.dir] + [x for c in commits for x in ("--commit", c)]
            if addr_ok:
                sargs.append("--address-ok")
            rc, matches, info = scan(rep, trial.dir, raw, sargs, a, repo)
            title = "disclosure scan on each commit, by class rule (an unanswered stop fails)"
            if matches is None:
                rep.row("r4", title, "FAIL", info)
                matches = []
            now, added, probs = tracked_answered(trial.dir, bt, branch)
            tracked_keys = answered_keys(now, trial.dir)
            local_keys, lprobs, have_local = ({}, [], False) if rep.public else local_answered(out_dir, trial.dir)
            new, judges, passed = [], [], []
            for m in matches:
                if m["verdict"] == "ok":
                    continue
                key = (m["class"], m["key"], m["hash"])
                stop_keys.append(key)
                if m["verdict"] == "judge":
                    judges.append(scan_line(m, rep.public))
                elif key in tracked_keys:
                    passed.append("info: answered by %s (tracked file): %s" % (tracked_keys[key],
                                                                               scan_line(m, rep.public)))
                elif key in local_keys:
                    passed.append("info: answered by %s (report %s): %s" % (local_keys[key][0], local_keys[key][1][:12],
                                                                            scan_line(m, rep.public)))
                else:
                    new.append("stop: " + scan_line(m, rep.public))
            lines = new + judges + passed + ["info: " + i for i in info]
            if matches is not None and rep.rows[-1][0] != "r4":
                rep.row("r4", title, "FAIL" if new else "JUDGE" if judges else "PASS", lines)
            wl = ["waiver: %s %s sha256 %s ruling %s" % (c, p, h[:12], rid) for c, p, h, rid in added]
            required = git(repo, "config", "--get", "proxenos.privatePatterns")[1].decode().strip() == "required"
            if required and not rep.public:
                for c, p, h, rid in added:
                    if (c, p, h) not in local_keys:
                        probs.append("stop: a waiver with no answered report: %s %s sha256 %s (%s)" % (c, p, h[:12],
                                                                                                    rid))
            probs += ["stop: " + x for x in lprobs]
            rep.row("rW", "answered-stop lines: well formed, rows present; waivers the range adds",
                    "FAIL" if probs else ("WAIVERS" if added else "PASS"),
                    probs + wl + (["info: %d answered line(s) on the base" % (len(now) - len(added))] if now else []))
            if added:
                rep.sections.append(("Waivers added by this range: %d" % len(added), wl))
        rep.sections.append(("Stop keys (class, place, sha256 of the line: what answered.txt's report lines match)",
                             ["K\t%s\t%s\t%s" % k for k in stop_keys]))
        node_row(rep, "r6", "tracker rulings base..merge (CI's form)", trial.dir,
                 ["tools/tracker/tracker.mjs", "rulings", bt, "HEAD"])
        node_row(rep, "r8", "tracker lint on the merge", trial.dir, ["tools/tracker/tracker.mjs", "lint"])
        node_row(rep, "r9", "evidence touched base..merge", trial.dir, ["tools/evidence/evidence.mjs", "touched", bt,
                                                                        "HEAD"])
        node_row(rep, "r9v", "evidence validate on the merge", trial.dir, ["tools/evidence/evidence.mjs", "validate"])
        row_ledger_form(rep, trial.dir, ledger_diff(trial.dir, mb, head), "range")
        row_census(rep, repo, changed, a)
        grammar, gwhy = evidence_grammar(trial.dir)
        tl = []
        for c in commits:
            sub = Report("x", rep.public)
            row_trailer_check(sub, trial.dir, c, bt, grammar, a, store_repo=repo)
            if sub.rows[0][2] != "N/A":
                tl += [(sub.rows[0][2], l) for l in sub.rows[0][3]]
        worst = max([RANK[v] for v, _ in tl] or [0])
        rep.row("r12", "each commit's Re-verified trailers: touched's grammar, shas and runs",
                {0: "PASS" if tl else "N/A", 1: "JUDGE", 3: "SKIPPED", 4: "FAIL"}[worst],
                [l for _, l in tl] or ["no Re-verified trailer"])
        r20_r21(rep, trial.dir, repo, mb, head, commits, msgs, grammar, gwhy, a)
        return finish(rep, out_dir, head, raw)
    finally:
        trial.close()
        shutil.rmtree(raw, ignore_errors=True)


def r20_r21(rep, tree, repo, mb, head, commits, msgs, grammar, gwhy, a):
    t20 = "a test the range adds that no record or batch names"
    t21 = "a splice claim the run does not show"
    if grammar is None:
        rep.row("r20", t20, "SKIPPED", [gwhy])
        rep.row("r21", t21, "SKIPPED", [gwhy])
        return
    try:
        fns = test_fns_added(tree, mb, head, grammar)
    except (RuntimeError, ValueError, KeyError) as e:
        rep.row("r20", t20, "SKIPPED", [str(e)])
        fns = None
    batches = ""
    for b in a.batch or []:
        batches += open(b, encoding="utf-8", errors="replace").read()
    unnamed = []
    for p, n, name in fns or []:
        tick = "`%s`" % name
        rc, out, _ = git(tree, "grep", "-l", "-F", "-e", tick, "--", "docs/")
        qual = re.search(r"`(?:[A-Za-z0-9_]+::)+%s`" % re.escape(name), batches)
        if not out.strip() and tick not in batches and not qual:
            unnamed.append("%s:%d: %s" % (p, n, name))
    if fns is None:
        pass
    elif not fns:
        rep.row("r20", t20, "N/A", ["no test fn added"])
    elif unnamed:
        rep.row("r20", t20 + " (a pin or not: the reader)", "JUDGE", unnamed)
    else:
        rep.row("r20", t20, "PASS", ["%d test fn(s), each named" % len(fns)])
    if is_public(a):
        rep.row("r21", t21, "N/A", ["local-only row"])
        return
    claims, missing = [], []
    for c in commits:
        for l in msgs[c].splitlines():
            names = [(m.start(), m.group(1)) for m in IDENT.finditer(l)]
            if not names:
                continue
            for im in RUN_ID.finditer(l):
                i = im.group(0)
                # the test a run id stands beside: the nearest backticked fn name on its line
                nearest = min(names, key=lambda x: abs(x[0] - im.start()))[1]
                meta, rdir = find_run(repo, i)
                if meta is None or meta.get("_unreadable"):
                    missing.append("%s: run %s has no readable meta.json" % (c[:12], i))
                    continue
                argv = " ".join((meta.get("target") or {}).get("argv") or [])
                logs = ""
                for f in ("stdout.log", "stderr.log"):
                    try:
                        logs += open(os.path.join(rdir, f), encoding="utf-8", errors="replace").read()
                    except OSError:
                        pass
                ran = (((meta.get("verdict") or {}).get("counts") or {}).get("tests") or {}).get("run", 0)
                claims.append(nearest)
                if not ran or (nearest not in argv and nearest not in logs):
                    missing.append("%s: run %s does not show %s selected (tests run %s)" % (c[:12], i, nearest, ran))
    if not claims and not missing:
        rep.row("r21", t21, "N/A", ["no run id named beside a test"])
    elif missing:
        rep.row("r21", t21 + " (the reader)", "JUDGE", missing)
    else:
        rep.row("r21", t21, "PASS", ["%d claim(s), each shown" % len(claims)])


def stage_post(a):
    repo = os.path.abspath(a.repo)
    rep = Report("post", is_public(a))
    rep.first = "MODE: POST (posting asked)" if a.post else "MODE: CHECK ONLY (nothing posted)"
    out_dir = a.out_dir or default_out_dir(repo, rep.public)
    raw = tempfile.mkdtemp(prefix="checks-raw-")
    text = open(a.file, "rb").read()
    kind = "reply on %s" % a.reply if a.reply else ("comment" if a.comment else "body")
    # --head resolved once, in this repository, as range does: a symbolic rev read inside the trial would name the
    # merge there, and every row below judges this one sha
    rc, out, _ = git(repo, "rev-parse", "--verify", "--quiet", a.head + "^{commit}")
    head = out.decode().strip() if rc == 0 else a.head  # unresolved: the trial's build says why (row rM)
    rep.header.append("PR #%s; %s; file %s sha256 %s; head %s%s" % (a.pr, kind, os.path.basename(a.file),
                                                                   sha256_bytes(text), head,
                                                                   "" if head == a.head else " (named %s)" % a.head))
    row_overrides(rep, a)
    base, why = resolve_base(repo, a)
    trial = Trial(repo, remote_url(repo, a.remote_url), base, why, a.keep)
    try:
        if sha256_bytes(text) != a.accepted_sha256:
            rep.row("r1", "the file equals its accepted sha256", "FAIL", ["sha256 %s, accepted %s" % (
                sha256_bytes(text), a.accepted_sha256)])
        else:
            rep.row("r1", "the file equals its accepted sha256", "PASS", [a.accepted_sha256])
        if a.reply:
            lead = [l for l in REPLY_LEADS if text.decode(errors="replace").lstrip().startswith(l)]
            rep.row("rR", "a reply file carries no lead (the post tool supplies the lead)",
                    "FAIL" if lead else "PASS", ["the file opens with %s" % lead[0]] if lead else [])
        ok = trial.build(rep, head)
        tree = trial.dir if ok else repo
        mt = trial.merge_tree() if ok else None
        row_factcheck(rep, tree, raw, repo, head, os.path.abspath(a.file), None, trial.merge_base(head) if ok else None,
                      (trial.dir, mt) if mt else None, trial.no_fail())
        lint = tool(tree, "scripts/check-private-addresses.py")
        if not lint:
            rep.row("r14", "address check on the text", "SKIPPED", ["no address script in the merge"])
            addr_ok = False
        else:
            rc, out, err = run(["python3", "-I", lint, "--message", os.path.abspath(a.file)], cwd=tree)
            addr_ok = rc == 0
            rep.row("r14", "address check on the text", "PASS" if addr_ok else "FAIL", [] if addr_ok else
                    tail(out + err, 10))
        rc, matches, info = scan(rep, tree, raw, ["--repo", tree, "--tree", tree, "--file", os.path.abspath(a.file)]
                                 + (["--address-ok"] if addr_ok else []), a, repo)
        if matches is None:
            rep.row("r4", "disclosure scan of the text", "FAIL", info)
        else:
            stops = ["stop: " + scan_line(m, rep.public) for m in matches if m["verdict"] == "stop"]
            judges = [scan_line(m, rep.public) for m in matches if m["verdict"] == "judge"]
            rep.row("r4", "disclosure scan of the text, by class rule", "FAIL" if stops else "JUDGE" if judges
                    else "PASS", stops + judges + ["info: " + i for i in info])
        row_run_heads(rep, repo, text.decode(errors="replace"), a, head)
        row_accepted(rep, text, a.accepted_copy, a)
        pr, perr = gh_json(["pr", "view", str(a.pr), "--repo", GH_REPO, "--json", "headRefName,headRefOid"])
        if pr is None:
            rep.row("r18h", "the PR's head is the named head", "FAIL", ["gh pr view failed: " + perr])
        else:
            rc2, o2, _ = run(["git", "ls-remote", remote_url(repo, a.remote_url), "refs/heads/" +
                              pr.get("headRefName", "")])
            remote = o2.decode().split("\t")[0].strip() if rc2 == 0 else ""
            good = pr.get("headRefOid") == head and remote == head
            rep.row("r18h", "the PR's head is the named head", "PASS" if good else "FAIL",
                    ["gh headRefOid %s; ls-remote %s; named %s" % (pr.get("headRefOid"), remote or "?", head)])
        if not a.post:
            rep.row("r18p", "post and read-back", "N/A", ["check-only run: nothing posted"])
            return finish(rep, out_dir, head, raw)
        if rep.verdict() in ("FAIL", "INCOMPLETE"):
            rep.row("r18p", "post and read-back", "N/A", ["an earlier row failed: nothing posted"])
            return finish(rep, out_dir, head, raw)
        if a.reply:
            post_reply(rep, a, repo, trial, text)
        elif a.comment:
            post_comment(rep, a, text)
        else:
            post_body(rep, a, text)
        return finish(rep, out_dir, head, raw)
    finally:
        trial.close()
        shutil.rmtree(raw, ignore_errors=True)


def read_back(fetch, want, tries=3):
    """fetch() -> text or None. A non-empty mismatch is retried a bounded number of times; an empty read-back is
    an instrument error, never a PASS. -> (verdict, line)"""
    got = None
    for i in range(tries):
        got = fetch()
        if not got:
            return "FAIL", "instrument error: the read-back is empty (nothing is known to have posted or not)"
        if want(got):
            return "PASS", "read-back sha256 %s" % sha256_bytes(got.encode())
        if i + 1 < tries:
            time.sleep(float(os.environ.get("CHECKS_RETRY_SECS", "2")))
    return "FAIL", "read-back sha256 %s differs (after %d reads)" % (sha256_bytes(got.encode()), tries)


def post_body(rep, a, text):
    # Not `gh pr edit`: it also reads organization data, so it refuses a token without `read:org`. This call needs
    # only the right to write to the pull request.
    rc, out, err = run([GH, "api", "-X", "PATCH", "repos/%s/pulls/%s" % (GH_REPO, a.pr), "--silent",
                        "-F", "body=@" + os.path.abspath(a.file)])
    if rc != 0:
        return rep.row("r18p", "body posted", "FAIL", tail(out + err, 6))

    def fetch():
        d, _ = gh_json(["pr", "view", str(a.pr), "--repo", GH_REPO, "--json", "body"])
        return (d or {}).get("body")
    v, line = read_back(fetch, lambda b: b.encode() == text)
    return rep.row("r18p", "body posted and read back raw (equal bytes)", v, ["posted sha256 %s; %s" % (
        sha256_bytes(text), line)])


def post_comment(rep, a, text):
    rc, out, err = run([GH, "pr", "comment", str(a.pr), "--repo", GH_REPO, "--body-file", os.path.abspath(a.file)])
    m = re.search(r"issuecomment-(\d+)", out.decode(errors="replace"))
    if rc != 0 or not m:
        return rep.row("r18p", "comment posted", "FAIL", tail(out + err, 6) or ["no comment id printed"])
    cid = m.group(1)

    def fetch():
        d, _ = gh_json(["api", "repos/%s/issues/comments/%s" % (GH_REPO, cid)])
        return (d or {}).get("body")
    v, line = read_back(fetch, lambda b: b.rstrip("\n") == text.decode(errors="replace").rstrip("\n"))
    return rep.row("r18p", "comment posted and read back by its id", v, ["comment id %s (for threads.sh "
                                                                         "close-round); %s" % (cid, line)])


def thread_of(a, ident):
    """A review thread's node id and isResolved, for a thread id or a comment id (as threads.sh matches)."""
    owner, name = GH_REPO.split("/", 1)
    q = ("query($o:String!,$n:String!,$p:Int!){repository(owner:$o,name:$n){pullRequest(number:$p){reviewThreads("
         "first:100){nodes{id isResolved comments(first:50){nodes{databaseId}}}}}}}")
    d, _ = gh_json(["api", "graphql", "-f", "query=" + q, "-f", "o=" + owner, "-f", "n=" + name, "-F",
                    "p=%s" % a.pr])
    try:
        nodes = d["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"]
    except (TypeError, KeyError):
        return None, None
    for t in nodes:
        ids = [str(c.get("databaseId")) for c in t["comments"]["nodes"]]
        if t["id"] == ident or str(ident) in ids:
            return t["id"], t["isResolved"]
    return None, None


def post_reply(rep, a, repo, trial, text):
    threads = os.environ.get("CHECKS_THREADS") or tool(trial.dir, "tools/review/threads.sh") or \
        os.path.join(repo, "tools", "review", "threads.sh")
    mode = ["--fixed", a.fixed] if a.fixed else ["--not-changed"]
    rc, out, err = run(["bash", threads, "reply", str(a.pr), a.reply] + mode + [text.decode()], cwd=repo,
                       env_extra={"GH_REPO": GH_REPO})
    m = re.search(r"discussion_r(\d+)|^(\d+)$", out.decode(errors="replace"), re.M)
    if rc != 0 or not m:
        return rep.row("r18p", "reply posted through threads.sh", "FAIL", tail(out + err, 6) or
                       ["threads.sh printed no reply id"])
    rid = m.group(1) or m.group(2)

    def fetch():
        d, _ = gh_json(["api", "repos/%s/pulls/comments/%s" % (GH_REPO, rid)])
        return (d or {}).get("body")
    v, line = read_back(fetch, lambda b: b.rstrip().endswith(text.decode().rstrip()))
    tid, resolved = thread_of(a, a.reply)
    lines = ["reply id %s; %s; thread %s resolved %s" % (rid, line, tid or "?", resolved)]
    if v == "PASS" and not resolved:
        v = "FAIL"
        lines.append("the thread is not resolved")
    return rep.row("r18p", "reply posted and read back by its own id; its thread resolved", v, lines)


# ---------------------------------------------------------------- the two test modes

FAKE_GH = r'''#!/usr/bin/env python3
# A fake gh for the checks tests: every posting call is logged; state lives beside this file.
import json, os, shutil, sys
d = os.path.dirname(os.path.abspath(__file__))
a = sys.argv[1:]
def log(x):
    open(os.path.join(d, "gh.log"), "a").write(x + "\n")
def read(n):
    p = os.path.join(d, n)
    return open(p).read() if os.path.exists(p) else ""
log("call " + " ".join(a[:2]))
if a[:2] == ["pr", "view"]:
    j = a[a.index("--json") + 1]
    if "baseRefName" in j:
        if os.environ.get("FAKE_BASE"):
            print(json.dumps({"baseRefName": os.environ["FAKE_BASE"], "number": 1}))
            sys.exit(0)
        sys.stderr.write("no pull requests found\n")
        sys.exit(1)
    if "headRefOid" in j:
        print(json.dumps({"headRefName": "main", "headRefOid": os.environ.get("FAKE_HEAD", "")}))
        sys.exit(0)
    if j == "body":
        print(json.dumps({"body": "" if os.environ.get("FAKE_EMPTY") else read("body") +
                          os.environ.get("FAKE_SUFFIX", "")}))
        sys.exit(0)
if a[:3] == ["api", "-X", "PATCH"] and a[3].endswith("/pulls/1") and a[a.index("-F") + 1].startswith("body=@"):
    log("POST edit")
    shutil.copy(a[a.index("-F") + 1][len("body=@"):], os.path.join(d, "body"))
    sys.exit(0)
if a[:2] == ["pr", "comment"]:
    log("POST comment")
    shutil.copy(a[a.index("--body-file") + 1], os.path.join(d, "comment"))
    print("https://github.invalid/o/r/pull/1#issuecomment-777")
    sys.exit(0)
if a[:1] == ["api"]:
    if a[1].endswith("/issues/comments/777"):
        print(json.dumps({"body": "" if os.environ.get("FAKE_EMPTY") else read("comment")}))
        sys.exit(0)
    if a[1].endswith("/pulls/comments/888"):
        print(json.dumps({"body": "" if os.environ.get("FAKE_EMPTY") else read("reply")}))
        sys.exit(0)
    if a[1] == "graphql":
        print(json.dumps({"data": {"repository": {"pullRequest": {"reviewThreads": {"nodes": [
            {"id": "PRRT_t", "isResolved": os.environ.get("FAKE_RESOLVED", "1") == "1",
             "comments": {"nodes": [{"databaseId": 555}]}}]}}}}}))
        sys.exit(0)
sys.exit(3)
'''

FAKE_THREADS = r'''#!/usr/bin/env bash
# A fake threads.sh: reply <pr> <id> --fixed <sha> <text> | --not-changed <text>
d=$(dirname "$0")
echo "POST reply" >>"$d/gh.log"
if [ "$4" = --fixed ]; then printf '**Fixed in `%s`.** %s' "${5:0:7}" "${@: -1}" >"$d/reply"
else printf '**Not changed.** %s' "${@: -1}" >"$d/reply"; fi
echo "https://github.invalid/o/r/pull/1#discussion_r888"
'''

TRACKER_STUB = r'''// A tracker stub for the checks tests: `lint` fails when the tree holds both LINT-RULE and LINT-BAD.
import { existsSync } from "node:fs";
const cmd = process.argv[2];
if (cmd === "lint") {
  if (existsSync("LINT-RULE") && existsSync("LINT-BAD")) { console.error("lint: LINT-BAD breaks LINT-RULE"); process.exit(1); }
  console.log("tracker stub lint: OK");
} else { console.log("tracker stub " + cmd + ": OK"); }
'''

FIXTURE_TOOLS = ["scripts/checks.py", "scripts/checks.sh", "scripts/check-change-text.py", "scripts/check-commit.sh",
                 "scripts/check-disclosure.py", "scripts/gitpath.py", "scripts/disclosure-classes.tsv",
                 "scripts/check-private-addresses.py",
                 "scripts/private-address-allowlist.tsv", ".githooks/commit-msg", "tools/evidence/evidence.mjs",
                 "tools/evidence/scopes.mjs"]
# Fixture literals are assembled at run time, so this file holds none its own scan classes match.
F_HOME = "/" + "Users/someone/x"
F_RR = "rr" + "-"
F_CL = "." + "claude/"
F_UUID = "123e4567" + "-e89b-12d3-a456-426614174000"


class T:
    """One test run's state: the throwaway repositories, the env every stage runs with, and the results."""

    def __init__(self, tmp, real):
        self.tmp, self.real = tmp, real
        self.results, self.unplaced = [], []
        self.me = os.path.abspath(__file__)
        self.home = os.path.join(tmp, "home")
        os.makedirs(self.home)
        self.ghdir = os.path.join(tmp, "gh")
        os.makedirs(self.ghdir)
        self.gh = os.path.join(self.ghdir, "gh")
        open(self.gh, "w").write(FAKE_GH)
        self.threads = os.path.join(self.ghdir, "threads.sh")
        open(self.threads, "w").write(FAKE_THREADS)
        os.chmod(self.gh, 0o755)
        os.chmod(self.threads, 0o755)
        self.env = {"HOME": self.home, "CHECKS_GH": self.gh, "CHECKS_RETRY_SECS": "0", "GIT_CONFIG_NOSYSTEM": "1",
                    "PROXENOS_ADDRESS_DENYLIST": os.path.join(tmp, "no-denylist"),
                    "PROXENOS_DISCLOSURE_PATTERNS": os.path.join(tmp, "no-private-list")}
        self.reports = os.path.join(tmp, "reports")
        self.n = 0

    def g(self, repo, *args):
        rc, out, err = run(["git", "-C", repo, "-c", "commit.gpgsign=false", "-c", "user.name=t", "-c",
                            "user.email=t@t.invalid", "-c", "core.hooksPath=/dev/null"] + list(args),
                           env_extra={"HOME": self.home})
        if rc != 0:
            raise RuntimeError("git %s: %s" % (" ".join(args), err.decode(errors="replace").strip()))
        return out.decode(errors="replace").strip()

    def write(self, repo, rel, text):
        p = os.path.join(repo, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def stage(self, args, env=None, cwd=None):
        self.n += 1
        e = dict(self.env)
        e.update(env or {})
        rc, out, err = run(["python3", "-I", self.me] + args + ["--out-dir", self.reports], env_extra=e, cwd=cwd)
        txt = out.decode(errors="replace")
        m = re.search(r"report (\S+)", txt)
        path = m.group(1) if m else ""
        if path and not os.path.isabs(path):
            path = os.path.abspath(path)  # public mode names it relative to the working directory
        body = open(path).read() if path and os.path.isfile(path) else ""
        return rc, body, txt + err.decode(errors="replace")

    def expect(self, label, body, rid, want, placed=True, why=""):
        if not placed:
            self.unplaced.append("%s %s: %s" % (rid, label, why))
            return
        m = re.search(r"^%s\s+(\S+)" % re.escape(rid), body, re.M)
        v = m.group(1) if m else "(no row)"
        self.results.append((v in want, label, rid, "/".join(want), v))

    def check(self, label, cond, got=""):
        self.results.append((bool(cond), label, "-", "true", got or str(bool(cond))))

    def row_lines(self, body, rid):
        """The indented lines under a report's row, so a check can name the line it means, not only the word."""
        m = re.search(r"^%s\s.*\n((?:[ \t]+.*\n?)*)" % re.escape(rid), body, re.M)
        return m.group(1).splitlines() if m else []

    def gh_calls(self):
        p = os.path.join(self.ghdir, "gh.log")
        lines = open(p).read().splitlines() if os.path.exists(p) else []
        open(p, "w").close()
        return [l for l in lines if l.startswith("POST")]


def run_tests(a):
    # The plants judge local mode; a test run under CI must not inherit public mode (one plant asks for it).
    os.environ.pop("CI", None)
    # Each plant sets GIT_EDITOR as the hook would see it; an inherited one would decide "edited" for them.
    os.environ.pop("GIT_EDITOR", None)
    tmp = tempfile.mkdtemp(prefix="checks-test-")
    t = T(tmp, real=bool(a.self_test))
    try:
        if a.self_test:
            real_setup(t, os.path.abspath(a.repo))
        else:
            hermetic_setup(t)
        plants(t)
        if a.self_test:
            real_plants(t)
    except RuntimeError as e:
        t.results.append((False, "the test run stopped: %s" % e, "-", "-", "error"))
    finally:
        print("checks %s (%d checks):" % ("--self-test" if a.self_test else "--test", len(t.results)))
        for ok, label, rid, want, v in t.results:
            print("  %s %-5s want %-14s got %-14s %s" % ("ok  " if ok else "MISS", rid, want, v, label))
        for u in t.unplaced:
            print("  UNPLACED %s" % u)
        bad = [r for r in t.results if not r[0]]
        if t.unplaced:
            print("TEST: INSTRUMENT ERROR (%d plant(s) not placed; %d of %d placed checks as planted)" % (
                len(t.unplaced), len(t.results) - len(bad), len(t.results)))
        else:
            print("checks.py %s: %s (%d of %d as planted)" % ("--self-test" if a.self_test else "--test",
                                                              "PASS" if t.results and not bad else "FAIL",
                                                              len(t.results) - len(bad), len(t.results)))
        if a.keep:
            print("kept %s" % tmp)
        else:
            shutil.rmtree(tmp, ignore_errors=True)
    return 0 if t.results and not t.unplaced and not [r for r in t.results if not r[0]] else 1


def hermetic_setup(t):
    """A remote with its own tiny tree: the tools under test, a tracker stub, a ledger and a transcripts folder."""
    src = os.path.dirname(HERE)
    t.remote = os.path.join(t.tmp, "remote")
    os.makedirs(t.remote)
    t.g(t.remote, "init", "-q", "-b", "main")
    for rel in FIXTURE_TOOLS:
        os.makedirs(os.path.dirname(os.path.join(t.remote, rel)), exist_ok=True)
        shutil.copy(os.path.join(src, rel), os.path.join(t.remote, rel))
    t.write(t.remote, "tools/tracker/tracker.mjs", TRACKER_STUB)
    t.write(t.remote, "docs/decisions/rulings.md", "| Id | Date | Decision |\n|---|---|---|\n| %stest-row-1 | "
            "2026-01-01 | Spent. A fixture row. |\n" % F_RR)
    t.write(t.remote, "docs/prds/x/results/transcripts/T0/README.md", "A transcripts folder.\n")
    t.write(t.remote, "docs/named-tests.md", "Pins `a_named_case`.\n")
    t.write(t.remote, "README.md", "fixture\n")
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "fixture base")
    t.main = t.g(t.remote, "rev-parse", "HEAD")
    t.work = os.path.join(t.tmp, "work")
    run(["git", "clone", "-q", t.remote, t.work], env_extra={"HOME": t.home})
    t.g(t.work, "checkout", "-q", "-b", "feature")


def real_setup(t, real):
    """A remote that is a shared clone of THIS repository at its origin/main, and a work clone of it."""
    common = os.path.abspath(os.path.join(real, git_out(real, "rev-parse", "--git-common-dir")))
    t.main = git_out(real, "rev-parse", "refs/remotes/origin/main")
    t.remote = os.path.join(t.tmp, "remote")
    run(["git", "clone", "-q", "--shared", common, t.remote])
    t.g(t.remote, "checkout", "-q", "-B", "main", t.main)
    t.work = os.path.join(t.tmp, "work")
    run(["git", "clone", "-q", "--shared", t.remote, t.work])
    t.g(t.work, "checkout", "-q", "-b", "feature", t.main)
    # the tools under test, over main's, in one commit on the remote's main (the merge runs the merge's tools)
    src = os.path.dirname(HERE)
    for rel in FIXTURE_TOOLS:
        os.makedirs(os.path.dirname(os.path.join(t.remote, rel)), exist_ok=True)
        shutil.copy(os.path.join(src, rel), os.path.join(t.remote, rel))
    t.write(t.remote, "docs/named-tests.md", "Pins `a_named_case`.\n")
    t.write(t.remote, "docs/decisions/pending/zz-checks-self-test.md", "| Id | Date | Decision |\n|---|---|---|\n"
            "| %stest-row-1 | 2026-01-01 | Spent. A fixture row. |\n" % F_RR)
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "--allow-empty", "-m", "the tools under test")
    t.main = t.g(t.remote, "rev-parse", "HEAD")
    t.g(t.work, "fetch", "-q", "origin")
    t.g(t.work, "reset", "-q", "--hard", "origin/main")


DIFF_TRAILERS = [  # (trailer, verdict): the verdicts the copy in NODE_EVAL gave before readTrailer replaced it
    ("Re-verified: rec-a a_pin — splice the drop 20261205-101500Z-123-000001 at 2b74ec56", "ok"),
    ("Re-verified: rec-a — splice the drop 20261205-101500Z-123-000001 at 2b74ec56", "whole"),
    ("Re-verified: rec-a a_pin — splice the drop with no run id at 2b74ec56", "how"),
    ("Re-verified: rec-a a_pin — splice the drop 20261205-101500Z-123-000001", "how"),
    ("Re-verified: rec-a a_pin — mechanical: renamed only", "ok"),
    ("Re-verified: rec-a — mechanical: renamed only", "whole"),
    ("Re-verified: rec-a — operator ruling 2026-12-05", "ok"),
    ("Re-verified: rec-a a_pin — operator ruling 2026-12-05 on the desk", "ok"),
    ("Re-verified: rec-a a_pin — reran it by hand", "how"),
    ("Re-verified: rec-a a_pin - mechanical: a hyphen, not the dash", "shape"),
    ("Re-verified: rec-a two words — mechanical: x", "shape"),
    ("Re-verified: rec\u2014a a_pin — mechanical: an em dash in the record token", "ok"),
    ("Re-verified: rec-a a_pin — mechanical:", "how"),
    ("Re-verified:rec-a a_pin — mechanical: no space after the colon", "shape"),
]


def plants(t):
    """The plants both modes run: each feature this command has, one control and one plant."""
    W, R = t.work, ["--repo", t.work, "--remote-url", t.remote]
    # touched's reading of a trailer: evidence.mjs's readTrailer, the verdicts the removed copy gave (f6)
    kind = {None: "ok", "only an operator ruling may cover a whole record; name the pin": "whole"}
    try:
        got = Grammar("file://" + os.path.join(os.path.dirname(HERE), "tools", "evidence", "evidence.mjs")).eval(
            trailers=[x for x, _ in DIFF_TRAILERS])["problems"]
        got = [kind.get(p) or ("how" if p.startswith("the how must be") else "shape" if p.startswith("not `")
                               else p) for p in got]
    except (RuntimeError, ValueError, KeyError) as e:
        got = [str(e)]
    t.check("readTrailer: the 14 trailers read as the copy it replaced read them", got == [v for _, v in DIFF_TRAILERS],
            "%d differ" % sum(g != v for g, (_, v) in zip(got, DIFF_TRAILERS)))
    # scripts/gitpath.py: the one C-quoted path reading both scanners load from beside themselves
    lone = os.path.join(t.tmp, "lone")
    os.makedirs(lone)
    for name in ("check-disclosure.py", "check-change-text.py"):
        shutil.copy(os.path.join(HERE, name), os.path.join(lone, name))
        rc, _, err = run(["python3", "-I", os.path.join(lone, name), "--out", os.path.join(lone, "out")])
        t.check("%s without scripts/gitpath.py beside it: exit 2, naming it, never a run without it" % name,
                rc == 2 and "gitpath.py" in err.decode(errors="replace"), "exit %d" % rc)
    exits = os.path.join(t.tmp, "exits")
    os.makedirs(exits)
    open(os.path.join(exits, "gitpath.py"), "w").write("import sys\nsys.exit(0)\n")
    for name in ("check-disclosure.py", "check-change-text.py"):
        shutil.copy(os.path.join(HERE, name), os.path.join(exits, name))
        rc, _, err = run(["python3", "-I", os.path.join(exits, name), "--out", os.path.join(exits, "out")])
        t.check("%s beside a gitpath.py that exits 0: exit 2, naming it, never a run that passes" % name,
                rc == 2 and "gitpath.py" in err.decode(errors="replace"), "exit %d" % rc)
    broken = os.path.join(t.tmp, "broken")
    os.makedirs(broken)
    open(os.path.join(broken, "gitpath.py"), "w").write("def c_unquote(:\n")
    for name in ("check-disclosure.py", "check-change-text.py"):
        shutil.copy(os.path.join(HERE, name), os.path.join(broken, name))
        rc, _, err = run(["python3", "-I", os.path.join(broken, name), "--out", os.path.join(broken, "out")])
        e = err.decode(errors="replace")
        t.check("%s beside a gitpath.py with a syntax error: exit 2, naming it and the error, never a traceback" % name,
                rc == 2 and "gitpath.py" in e and "SyntaxError" in e and "Traceback" not in e, "exit %d" % rc)
    spec = importlib.util.spec_from_file_location("gitpath", os.path.join(HERE, "gitpath.py"))
    gp = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gp)
    cases = [(b'"docs/n\\303\\251.md"', "docs/n\u00e9.md".encode()), (b'"a\\tb"', b"a\tb"),
             (b'"a\\"b"', b'a"b'), (b'"\\8\\9x"', b"89x"), (b'"\\400"', b"400"), (b"plain", b"plain"),
             (b'"end\\"', b"end\\"), (b'"\\800"', b"800")]

    def unq(q):
        try:
            return gp.c_unquote(q)
        except ValueError as e:
            return "error: %s" % e

    t.check("gitpath.c_unquote: three octal digits are one byte; an 8, a 9 or a value over 255 is a one-character "
            "escape, never an error", all(unq(q) == want for q, want in cases),
            " ".join(repr(unq(q)) for q, _ in cases))
    co = "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\n"
    msg = os.path.join(t.tmp, "msg.txt")
    open(msg, "w").write("docs: a note\n\nOne line of docs.\n\n" + co)

    def reset(to=None):
        t.g(W, "reset", "-q", "--hard", to or t.main)
        t.g(W, "clean", "-q", "-fdx", "-e", ".panoptest")

    # --- staged
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    for rid in ("rM", "r2", "r3", "r4", "r14"):
        t.expect("staged control", body, rid, ("PASS", "N/A"))
    t.check("staged control: exit 0 or 1, never 3", rc in (0, 1), str(rc))
    # r3 by class: a NOT FOUND owed or future id FAILS; a NOT FOUND path alone stays JUDGE
    for what, cite, want in (("an owed id with no item", "owed t1/77", "FAIL"),
                             ("a future id with no file", "future/9999", "FAIL"),
                             ("a path the tree lacks, alone", "`docs/no-such-page-planted.md`", "JUDGE")):
        cited = os.path.join(t.tmp, "msg-r3-class.txt")
        open(cited, "w").write("docs: a note\n\nIt rests on %s.\n\n%s" % (cite, co))
        rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never"] + R)
        t.expect("staged plant: r3 by class: %s is %s" % (what, want), body, "r3", (want,))
    t.check("staged: the base is named, and where it came from", "base main at " in body and "no PR found" in body)
    # r3: the text's path is cut as a literal, so a message path holding a space still FAILS a missing owed id
    spaced_dir = os.path.join(t.tmp, "msg dir")
    os.makedirs(spaced_dir, exist_ok=True)
    cited = os.path.join(spaced_dir, "msg-r3-spaced.txt")
    open(cited, "w").write("docs: a note\n\nIt rests on owed t1/77.\n\n%s" % co)
    rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never"] + R)
    t.expect("staged plant: r3 by class: an owed id with no item, from a message path holding a space, is FAIL", body,
             "r3", ("FAIL",))
    # r3: an owed or future id whose file the branch's own commits delete is FOUND (rr-text-forms-r1-triage-1)
    t.write(W, "docs/prds/rr/owed/t1/66-gone.md", "# owed\n")
    t.write(W, "docs/future/9966-gone.md", "# future\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: files two\n\n" + co)
    t.g(W, "rm", "-q", "docs/prds/rr/owed/t1/66-gone.md", "docs/future/9966-gone.md")
    t.g(W, "commit", "-q", "-m", "docs: retires two\n\n" + co)
    t.write(W, "docs/note.md", "A note, again.\n")
    t.g(W, "add", "-A")
    cited = os.path.join(t.tmp, "msg-r3-gone.txt")
    open(cited, "w").write("docs: a note\n\nIt retires owed t1/66 and future/9966.\n\n%s" % co)
    rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never"] + R)
    t.expect("staged plant: r3: an owed and a future id the branch's commits delete are FOUND", body, "r3", ("PASS",))
    reset()
    if not t.real:
        # r3 in staged: owed and future ids are read at the trial merge with the patch applied
        # (rr-text-forms-staged-merge-1); the control cites an id filed nowhere
        rmain = t.g(t.remote, "rev-parse", "main")
        t.write(t.remote, "docs/future/9977-filed-on-main.md", "# future\n")
        t.write(t.remote, "docs/prds/rr/owed/t1/78-filed-on-main.md", "# owed\n")
        t.g(t.remote, "add", "-A")
        t.g(t.remote, "commit", "-q", "-m", "main files two after the fork\n\n" + co)
        t.write(W, "docs/prds/rr/owed/t1/79-staged.md", "# owed\n")
        t.g(W, "add", "-A")
        for what, cite, want in (("an owed and a future id filed on main after the fork, and an owed id the staged "
                                  "patch adds, are FOUND", "owed t1/78, future/9977 and owed t1/79", "PASS"),
                                 ("control: an owed id filed nowhere is FAIL", "owed t1/89", "FAIL")):
            cited = os.path.join(t.tmp, "msg-r3-merge.txt")
            open(cited, "w").write("docs: a note\n\nIt rests on %s.\n\n%s" % (cite, co))
            rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never"] + R)
            t.expect("staged plant: r3: " + what, body, "r3", (want,))
        # --local-base reads the clone's origin/main, not fetched: an owed id filed on main since then reads NOT
        # FOUND, so it is JUDGE with the reason, never FAIL (rr-900-review1-triage-1)
        cited = os.path.join(t.tmp, "msg-r3-local.txt")
        open(cited, "w").write("docs: a note\n\nIt rests on owed t1/78.\n\n%s" % co)
        rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never", "--local-base"] + R)
        t.expect("staged plant: r3 --local-base: an owed id filed on main after the last fetch is JUDGE", body, "r3",
                 ("JUDGE",))
        t.check("staged plant: r3 --local-base: the JUDGE says why it is not a FAIL", "not a FAIL: --local-base" in body)
        # --base <sha> merges a commit, not a fetched base: an owed id filed on main after it reads NOT FOUND, so it
        # is JUDGE with the reason, never FAIL (rr-tf-delta2-triage-1)
        rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never", "--base", rmain] + R)
        t.expect("staged plant: r3 --base <sha>: an owed id filed on main after that commit is JUDGE", body, "r3",
                 ("JUDGE",))
        t.check("staged plant: r3 --base <sha>: the JUDGE says why it is not a FAIL", "not a FAIL: --base " in body)
        t.g(t.remote, "reset", "-q", "--hard", rmain)
        reset()
        # with no merge (the staged patch does not apply on it), the ids are read at the head: a NOT FOUND owed id,
        # here one the branch's commits delete, is JUDGE with the reason, never FAIL (rr-900-review1-triage-1)
        t.write(W, "docs/prds/rr/owed/t1/65-gone.md", "# owed\n")
        t.g(W, "add", "-A")
        t.g(W, "commit", "-q", "-m", "docs: files one\n\n" + co)
        t.g(W, "rm", "-q", "docs/prds/rr/owed/t1/65-gone.md")
        t.g(W, "commit", "-q", "-m", "docs: retires one\n\n" + co)
        t.write(t.remote, "docs/clash.md", "Main's line.\n")
        t.g(t.remote, "add", "-A")
        t.g(t.remote, "commit", "-q", "-m", "main adds a file the patch adds too\n\n" + co)
        t.write(W, "docs/clash.md", "The branch's line.\n")
        t.g(W, "add", "-A")
        cited = os.path.join(t.tmp, "msg-r3-nomerge.txt")
        open(cited, "w").write("docs: a note\n\nIt retires owed t1/65.\n\n%s" % co)
        rc, body, _ = t.stage(["staged", "--msg", cited, "--lint", "never"] + R)
        t.expect("staged plant: no merge: the patch does not apply on it", body, "rM", ("FAIL",))
        t.expect("staged plant: r3 with no merge: an owed id the branch deleted is JUDGE", body, "r3", ("JUDGE",))
        t.check("staged plant: r3 with no merge: the JUDGE says why it is not a FAIL",
                "not a FAIL: the ids were read at the head" in body)
        t.g(t.remote, "reset", "-q", "--hard", rmain)
        reset()
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    t.write(W, "docs/note.md", "Ran in %s today.\n" % F_HOME)
    t.g(W, "add", "-A")
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.expect("staged plant: a home path in an added line is a real hit", body, "r4", ("FAIL",))
    t.check("staged plant: a real hit is exit 3", rc == 3, str(rc))
    t.check("staged plant: the real hit is named by class and place", "real hit: fix before committing: P4-path "
            "docs/note.md:1" in body)
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--public"] + R)
    t.check("staged public mode: no matched text in the report or on stdout", F_HOME not in body and F_HOME not in out
            and "real hit" in body, str(rc))
    t.write(W, "docs/note.md", "See %srules/absent.md.\n" % F_CL)
    t.g(W, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.expect("staged plant: an advisory line only (an untracked .claude path)", body, "r4", ("PASS",))
    t.check("staged plant: advisory lines are exit 0 or 1, never 3", rc in (0, 1) and "advisory:" in body, str(rc))
    # a uuid (P2) is listed, never a real hit: in an added line outside crates/, and in the message
    t.write(W, "docs/note.md", "See the attachment %s.\n" % F_UUID)
    t.g(W, "add", "-A")
    umsg = os.path.join(t.tmp, "uuid-msg.txt")
    open(umsg, "w").write("docs: a uuid\n\nThe video is attachment %s.\n\n" % F_UUID + co)
    rc, body, _ = t.stage(["staged", "--msg", umsg, "--lint", "never"] + R)
    t.expect("staged plant: a uuid in an added line and the message is advisory", body, "r4", ("PASS",))
    t.check("staged plant: the uuid lines are listed, exit 0 or 1, never 3", rc in (0, 1) and
            any(l.strip().startswith("advisory: P2-uuid docs/note.md:1") for l in t.row_lines(body, "r4")) and
            any(l.strip().startswith("advisory: P2-uuid message line 3") for l in t.row_lines(body, "r4")), str(rc))
    open(os.path.join(t.tmp, "required-list"), "w").close()
    t.g(W, "config", "proxenos.privatePatterns", "required")
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.check("staged plant: a required private list that is missing is exit 2", rc == 2, str(rc))
    t.g(W, "config", "--unset", "proxenos.privatePatterns")
    reset()
    # round 1's findings: the scissors line, the hook's GIT_INDEX_FILE, a staged binary, a name holding " b/"
    sc = "# ------------------------ >8 ------------------------\n"
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    verbose = os.path.join(t.tmp, "verbose-msg.txt")
    open(verbose, "w").write("docs: a note\n\nOne line.\n\n" + co + sc + "# Do not modify or remove the line above.\n"
                             "# Everything below it will be ignored.\ndiff --git a/x b/x\n-was in %s\n" % F_HOME)
    hook_ed = {"GIT_INDEX_FILE": os.path.join(W, ".git", "index"), "GIT_EDITOR": "vi"}
    rc, body, _ = t.stage(["staged", "--msg", verbose, "--lint", "never"] + R, hook_ed)
    t.check("staged: an edited message (commit -v): below git's own cut line nothing is scanned", rc in (0, 1),
            str(rc))
    rc, body, _ = t.stage(["staged", "--msg", verbose, "--lint", "never"] + R, dict(hook_ed, GIT_EDITOR=":"))
    t.check("staged: an unedited message (-F, -m), git's comment and all: everything is scanned", rc == 3, str(rc))
    rc, body, _ = t.stage(["staged", "--msg", verbose, "--lint", "never"] + R)
    t.check("staged: outside git's hook nothing says the message is edited: everything is scanned", rc == 3, str(rc))
    plainf = os.path.join(t.tmp, "plain-scissors-msg.txt")
    open(plainf, "w").write("docs: a note\n\nOne line.\n\n" + co + sc + "%s\n" % F_HOME)
    rc, body, _ = t.stage(["staged", "--msg", plainf, "--lint", "never"] + R, hook_ed)
    t.check("staged: a scissors line with no git comment is scanned through, edited or not", rc == 3, str(rc))
    idx = os.path.join(W, ".git", "index")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R, {"GIT_INDEX_FILE": idx})
    t.expect("staged under git's GIT_INDEX_FILE: the merge is made in the throwaway clone", body, "rM", ("PASS",))
    reset()
    before = open(idx, "rb").read()
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R, {"GIT_INDEX_FILE": idx})
    t.check("staged under GIT_INDEX_FILE with nothing staged: the committer's index is byte-equal after",
            open(idx, "rb").read() == before)
    with open(os.path.join(W, "blob.bin"), "wb") as f:
        f.write(b"\x00\x01" + ("sk" + "-ant-api03-" + "z" * 20).encode() + b"\x00\n")
    t.write(W, "docs/x b/scripts/disclosure-classes.tsv", "ran in %s\n" % F_HOME)
    t.g(W, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.check("staged: a staged binary's secret is a real hit", "P9-secret blob.bin" in body and rc == 3, str(rc))
    t.check("staged: a name holding ' b/' is read whole, its home path a real hit",
            "real hit: fix before committing: P4-path docs/x b/scripts/disclosure-classes.tsv:1" in body)
    # no merge: the answered file and the ledger come from the index, never the unstaged worktree
    kl = re.search(r"^K\tP4-path\tdocs/x b/scripts/disclosure-classes.tsv\t([0-9a-f]{64})$", body, re.M)
    t.write(W, "docs/decisions/answered/feature.tsv", "P4-path\tdocs/x b/scripts/disclosure-classes.tsv\t%s\t"
            "%sunstaged-row-1\n" % (kl.group(1) if kl else "0" * 64, F_RR))
    t.write(W, "docs/decisions/pending/unstaged.md", "| Id | Date | Decision |\n|---|---|---|\n| %sunstaged-row-1 | "
            "2026-01-01 | Spent. Unstaged. |\n" % F_RR)
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never", "--repo", W, "--remote-url",
                           os.path.join(t.tmp, "no-such-remote")])
    t.check("staged, no merge: judged on the head with the staged patch, unstaged waivers ignored",
            rc == 3 and "judged on the head with the staged patch (no merge)" in body and
            "real hit: fix before committing: P4-path docs/x b/scripts/disclosure-classes.tsv:1" in body and
            not re.search(r"answered by .*docs/x b/scripts/disclosure-classes\.tsv", body), str(rc))
    t.expect("staged without --local-base (a hand run): a failed fetch is a FAIL", body, "rM", ("FAIL",))
    # --local-base, the commit-msg hook's form: no gh call, no fetch, the merge made on the local origin/main
    nowhere = ["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", W, "--remote-url",
               os.path.join(t.tmp, "no-such-remote")]
    open(os.path.join(t.ghdir, "gh.log"), "w").close()
    rc, body, _ = t.stage(nowhere)
    ghlog = open(os.path.join(t.ghdir, "gh.log")).read()
    t.expect("staged --local-base, an unreachable remote: the merge is made on the local base", body, "rM", ("PASS",))
    t.check("staged --local-base: no gh call; the header names the base as local and not fetched",
            ghlog == "" and "(main (--local-base: no PR lookup); the local origin/main, not fetched" in body,
            "%d gh call(s)" % len(ghlog.splitlines()))
    t.check("staged --local-base: the merge's scan still refuses the real hit", rc == 3, str(rc))
    # no commit yet (an unborn HEAD): judged against the empty tree, everything staged scanned; never a crash
    U = os.path.join(t.tmp, "unborn")
    run(["git", "init", "-q", U], env_extra={"HOME": t.home})
    t.write(U, "docs/page.md", "A page.\n")
    t.g(U, "add", "-A")
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U])
    t.check("staged, no commit yet: a finished report against the empty tree, never a crash",
            rc in (0, 1) and "VERDICT:" in out and "Traceback" not in out and "no commit yet" in body, str(rc))
    t.write(U, "scripts/check-change-text.py", open(os.path.join(HERE, "check-change-text.py")).read())
    t.write(U, "scripts/gitpath.py", open(os.path.join(HERE, "gitpath.py")).read())
    t.g(U, "add", "-A")
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U])
    t.expect("staged, no commit yet, the change-text tool staged: r3 is SKIPPED (no commit to resolve it against)",
             body, "r3", ("SKIPPED",))
    t.check("staged, no commit yet, the change-text tool staged: the report is finished", "VERDICT:" in out, str(rc))
    t.write(U, "docs/leak.md", "Ran in %s.\n" % F_HOME)
    t.g(U, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U])
    t.check("staged, no commit yet: a real hit in the staged files still refuses (exit 3)",
            rc == 3 and "real hit: fix before committing: P4-path docs/leak.md:1" in body, str(rc))
    # A git first on PATH that refuses the trial's call FAKE_GIT_REFUSE names (clone, apply, checkout, merge, init),
    # naming the directory git would name (a clone's source; resolved, under FAKE_GIT_PHYSICAL), logs every call's
    # arguments to FAKE_GIT_LOG, and passes every other call to the real git
    fake = os.path.join(t.tmp, "fakegit")
    os.makedirs(fake)
    open(os.path.join(fake, "git"), "w").write(
        "#!/bin/sh\n"
        "dir=''; prev=''\n"
        "for a; do [ \"$prev\" = -C ] && dir=$a; prev=$a; done\n"
        "sub=''\n"
        "[ -n \"$FAKE_GIT_LOG\" ] && printf '%%s\\n' \"$*\" >> \"$FAKE_GIT_LOG\"\n"
        "case \" $* \" in\n"
        "  *' clone -q '*) sub=clone; last=''; for a; do dir=$last; last=$a; done ;;\n"
        "  *' apply --index '*) sub=apply ;;\n"
        "  *' checkout -q '*) sub=checkout ;;\n"
        "  *' merge -q '*) sub=merge ;;\n"
        "  *' init -q '*) for last; do :; done; case \"$last\" in */trial) sub=init; dir=$last ;; esac ;;\n"
        "esac\n"
        "if [ -n \"$sub\" ] && [ \"$FAKE_GIT_REFUSE\" = \"$sub\" ]; then\n"
        "  [ -n \"$FAKE_GIT_PHYSICAL\" ] && dir=\"$(cd \"$(dirname \"$dir\")\" && pwd -P)/$(basename \"$dir\")\"\n"
        "  echo \"fatal: planted $sub failure in $dir\" >&2; exit 128\n"
        "fi\n"
        "exec %s \"$@\"\n" % shutil.which("git"))
    os.chmod(os.path.join(fake, "git"), 0o755)
    fake_path = fake + os.pathsep + os.environ.get("PATH", "")
    U2 = os.path.join(t.tmp, "unborn-noapply")
    run(["git", "init", "-q", U2], env_extra={"HOME": t.home})
    t.write(U2, "docs/page.md", "a trailing space \n")
    t.g(U2, "add", "-A")
    # the committer's apply.whitespace=error does not reach the trial's apply
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U2],
                            env={"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "apply.whitespace",
                                 "GIT_CONFIG_VALUE_0": "error"})
    t.check("staged, no commit yet, the committer's apply.whitespace=error and a line ending in a space: the staged "
            "patch still applies, and r2 is not skipped for want of a tree",
            "judged on the empty tree with the staged patch (no commit yet)" in body
            and "no merge to run it from" not in body, str(rc))
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U2],
                            env={"PATH": fake_path, "FAKE_GIT_REFUSE": "apply"})
    t.check("staged, no commit yet, a staged patch git apply refuses: the header names the empty tree it was "
            "judged on, the report is finished, r2 is SKIPPED",
            "judged on an empty tree (no commit yet): the staged patch did not apply to it" in body
            and "no tree was made" not in body and "VERDICT:" in out
            and re.search(r"^r2\s+SKIPPED", body, re.M) is not None, str(rc))
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U2, "--public"],
                            env={"PATH": fake_path, "FAKE_GIT_REFUSE": "init"})
    init_lines = t.row_lines(body, "rM")
    t.check("staged --public, no commit yet, git init fails: rM FAIL, and git's own line has the throwaway directory "
            "masked, no temporary path",
            re.search(r"^rM\s+FAIL", body, re.M) is not None
            and any("planted init failure in <throwaway>/trial" in l for l in init_lines)
            and not any("checks-" in l for l in init_lines), " | ".join(init_lines))
    # The merge path, in a clone of its own: drift under apply.ignoreWhitespace, both pins, and every masked row
    W4 = os.path.join(t.tmp, "work-pins")
    run(["git", "clone", "-q", t.remote, W4], env_extra={"HOME": t.home})
    t.g(W4, "checkout", "-q", "-b", "feature")
    t.write(W4, "docs/ws.md", "one\ntwo\nx y\nfour\nfive\n")
    t.g(W4, "add", "-A")
    t.g(W4, "commit", "-q", "-m", "docs: a page")
    t.g(W4, "checkout", "-q", "-b", "mainws")
    t.write(W4, "docs/ws.md", "one\ntwo\nx  y\nfour\nfive\n")
    t.g(W4, "commit", "-q", "-am", "docs: one line's spacing")
    t.g(W4, "update-ref", "refs/remotes/origin/main", "mainws")
    t.g(W4, "checkout", "-q", "feature")
    t.write(W4, "docs/ws.md", "one\ntwo\nx y\nFOUR\nfive\n")
    t.g(W4, "add", "-A")
    P4 = ["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", W4]
    ignore_ws = {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "apply.ignoreWhitespace", "GIT_CONFIG_VALUE_0": "change"}
    rc, body, _ = t.stage(P4, env=ignore_ws)
    t.check("staged, the committer's apply.ignoreWhitespace=change: a staged patch the base's spacing change breaks "
            "still fails to apply on the merge (rM FAIL), as git merge conflicts there",
            re.search(r"^rM\s+FAIL", body, re.M) is not None and "does not apply on that merge" in body, str(rc))
    t.g(W4, "reset", "-q", "--hard")
    t.write(W4, "docs/sp.md", "a trailing space \n")
    t.g(W4, "add", "-A")
    ws_error = {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "apply.whitespace", "GIT_CONFIG_VALUE_0": "error"}
    rc, body, _ = t.stage(P4, env=ws_error)
    t.check("staged, the committer's apply.whitespace=error and a line ending in a space: the staged patch applies on "
            "the merge (rM PASS)", re.search(r"^rM\s+PASS", body, re.M) is not None, str(rc))
    for sub in ("apply", "checkout", "merge"):
        rc, body, _ = t.stage(P4 + ["--public"], env={"PATH": fake_path, "FAKE_GIT_REFUSE": sub})
        rm = t.row_lines(body, "rM")
        t.check("staged --public, the trial's %s fails: rM FAIL, git's line has the throwaway directory masked" % sub,
                re.search(r"^rM\s+FAIL", body, re.M) is not None
                and any("planted %s failure in <throwaway>/trial" % sub in l for l in rm)
                and not any("checks-" in l for l in rm), " | ".join(rm))
    real_tmp = os.path.join(t.tmp, "tmp-real")
    link_tmp = os.path.join(t.tmp, "tmp-link")
    os.makedirs(real_tmp)
    os.symlink(real_tmp, link_tmp)
    rc, body, _ = t.stage(P4 + ["--public"], env={"PATH": fake_path, "FAKE_GIT_REFUSE": "checkout",
                                                  "FAKE_GIT_PHYSICAL": "1", "TMPDIR": link_tmp})
    rm = t.row_lines(body, "rM")
    t.check("staged --public, TMPDIR a symlink and git naming the directory as resolved: still masked",
            any("planted checkout failure in <throwaway>/trial" in l for l in rm)
            and not any(real_tmp in l or "checks-" in l for l in rm), " | ".join(rm))
    # A clone the trial cannot make: git names its source, the repository's common git directory. The trial then
    # falls back to an empty tree, so the same run logs the clone's arguments and that tree's git init.
    argv_log = os.path.join(t.tmp, "fakegit-argv.log")
    rc, body, _ = t.stage(P4 + ["--public"], env={"PATH": fake_path, "FAKE_GIT_REFUSE": "clone",
                                                  "FAKE_GIT_LOG": argv_log})
    rm = t.row_lines(body, "rM")
    t.check("staged --public, the trial's clone fails and git names its source: rM FAIL, the repository's git "
            "directory masked, no path of the repository's",
            re.search(r"^rM\s+FAIL", body, re.M) is not None
            and any("planted clone failure in <repo-git-dir>" in l for l in rm)
            and not any(W4 in l or os.path.realpath(W4) in l for l in rm), " | ".join(rm))
    t.stage(["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", U2],
            env={"PATH": fake_path, "FAKE_GIT_LOG": argv_log})
    made = [l for l in open(argv_log).read().splitlines() if l.startswith(("clone ", "init "))]
    t.check("the trial's clone, its git init with no commit yet, and the empty tree's git init each take no template "
            "(--template=)",
            any(l.startswith("clone ") for l in made) and any(l.endswith("/trial") for l in made if l.startswith("init "))
            and any(l.endswith("empty-tree") for l in made) and all("--template=" in l.split() for l in made),
            " | ".join(made))
    t.g(W4, "update-ref", "-d", "refs/remotes/origin/main")
    rc, body, _ = t.stage(P4, env=ws_error)
    t.check("staged, no local origin/main, the committer's apply.whitespace=error and a line ending in a space: the "
            "staged patch applies on the head (the no-merge fallback)",
            "judged on the head with the staged patch (no merge)" in body, str(rc))
    # The trial's git reads no committer config: each case in a clone of its own, its local origin/main a branch
    # that edits `base`, the head committing `head` and staging `staged`
    def pins_case(tag, common, base, head, staged):
        d = os.path.join(t.tmp, "iso-" + tag)
        run(["git", "clone", "-q", t.remote, d], env_extra={"HOME": t.home})
        t.g(d, "checkout", "-q", "-b", "feature")
        for rel, text in common.items():
            t.write(d, rel, text)
        t.g(d, "add", "-A")
        t.g(d, "commit", "-q", "-m", "docs: common")
        t.g(d, "checkout", "-q", "-b", "base-" + tag)
        for rel, text in base.items():
            t.write(d, rel, text)
        t.g(d, "commit", "-q", "-am", "docs: the base's edit")
        t.g(d, "update-ref", "refs/remotes/origin/main", "base-" + tag)
        t.g(d, "checkout", "-q", "feature")
        if head:
            for rel, text in head.items():
                t.write(d, rel, text)
            t.g(d, "commit", "-q", "-am", "docs: the head's edit")
        for rel, text in staged.items():
            t.write(d, rel, text)
        t.g(d, "add", "-A")
        return ["staged", "--msg", msg, "--lint", "never", "--local-base", "--repo", d]
    seven = "".join("line %d\n" % i for i in range(1, 8))
    P5 = pins_case("context", {"docs/d.md": seven}, {"docs/d.md": seven.replace("line 6", "line six")}, {},
                   {"docs/d.md": seven.replace("line 7", "line seven")})
    rc, body, _ = t.stage(P5, env={"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "diff.context", "GIT_CONFIG_VALUE_0": "0"})
    t.check("staged, the committer's diff.context=0: a staged edit beside a line the base changed still fails to apply "
            "on the merge (rM FAIL)",
            re.search(r"^rM\s+FAIL", body, re.M) is not None and "does not apply on that merge" in body, str(rc))
    three = "one\ntwo\nthree\n"
    union = os.path.join(t.tmp, "union-attributes")
    open(union, "w").write("* merge=union\n")
    P6 = pins_case("union", {"docs/f.md": three}, {"docs/f.md": "one\nTWO-base\nthree\n"},
                   {"docs/f.md": "one\nTWO-head\nthree\n"}, {})
    rc, body, _ = t.stage(P6, env={"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "core.attributesFile",
                                   "GIT_CONFIG_VALUE_0": union})
    t.check("staged, the committer's core.attributesFile holds * merge=union: the conflicting merge is still a conflict "
            "(rM FAIL)", re.search(r"^rM\s+FAIL", body, re.M) is not None and "conflicts" in body, str(rc))
    # `git -c` hands its values to the git it starts through GIT_CONFIG_PARAMETERS
    rc, body, _ = t.stage(P6, env={"GIT_CONFIG_PARAMETERS": "'core.attributesfile'='%s'" % union})
    t.check("staged, core.attributesFile with merge=union passed as GIT_CONFIG_PARAMETERS: the conflicting merge is "
            "still a conflict (rM FAIL)", re.search(r"^rM\s+FAIL", body, re.M) is not None and "conflicts" in body,
            str(rc))
    xdg = os.path.join(t.tmp, "xdg")
    os.makedirs(os.path.join(xdg, "git"))
    open(os.path.join(xdg, "git", "attributes"), "w").write("* merge=union\n")
    rc, body, _ = t.stage(P6, env={"XDG_CONFIG_HOME": xdg})
    t.check("staged, the committer's XDG attributes file holds * merge=union (no core.attributesFile set): the "
            "conflicting merge is still a conflict (rM FAIL)",
            re.search(r"^rM\s+FAIL", body, re.M) is not None and "conflicts" in body, str(rc))
    # GIT_ATTR_SOURCE names a tree (one in the committer's repository, so the shared clone reaches it) to read
    # attributes from in place of the tree's own
    p6 = P6[-1]
    blob = run(["git", "-C", p6, "hash-object", "-w", "--stdin"], inp=b"* merge=union\n")[1].decode().strip()
    attr_tree = run(["git", "-C", p6, "mktree"], inp=("100644 blob %s\t.gitattributes\n" % blob).encode())[1] \
        .decode().strip()
    rc, body, _ = t.stage(P6, env={"GIT_ATTR_SOURCE": attr_tree})
    t.check("staged, the committer's GIT_ATTR_SOURCE names a tree whose .gitattributes holds * merge=union: the "
            "conflicting merge is still a conflict (rM FAIL)",
            re.search(r"^rM\s+FAIL", body, re.M) is not None and "conflicts" in body, str(rc))
    rc, out, _ = run(["git", "var", "GIT_ATTR_SYSTEM"], isolate=True)
    t.check("the trial's git reads no system attributes file: under its environment, git var GIT_ATTR_SYSTEM names "
            "none", rc == 1 and not out.strip(), "rc %d %r" % (rc, out))
    canary_home = os.path.join(t.tmp, "canary-home")
    os.makedirs(canary_home)
    open(os.path.join(canary_home, ".gitconfig"), "w").write("[merge]\n\tff = only\n")
    P7 = pins_case("canary", {"docs/g.md": three, "docs/h.md": three}, {"docs/h.md": "one\nTWO\nthree\n"},
                   {"docs/g.md": "one\nTWO\nthree\n"}, {})
    rc, body, _ = t.stage(P7, env={"HOME": canary_home})
    t.check("staged, the committer's global config sets merge.ff=only (a canary the trial must not see): a head and a "
            "base that diverge without conflict merge (rM PASS)", re.search(r"^rM\s+PASS", body, re.M) is not None,
            str(rc))
    om = t.g(W, "rev-parse", "refs/remotes/origin/main")
    t.g(W, "update-ref", "-d", "refs/remotes/origin/main")
    rc, body, _ = t.stage(nowhere)
    t.g(W, "update-ref", "refs/remotes/origin/main", om)
    t.check("staged --local-base, no local origin/main: the no-merge fallback, the real hit still refused",
            rc == 3 and "the local origin/main is absent" in body and
            "judged on the head with the staged patch (no merge)" in body and
            "real hit: fix before committing: P4-path docs/x b/scripts/disclosure-classes.tsv:1" in body, str(rc))
    reset()
    # round 2's findings: a copy whose source is edited, an edited message's comment lines, diff.noprefix
    t.write(W, "docs/src.md", "".join("line %d of a source file\n" % i for i in range(10)))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a source\n\n" + co)
    t.write(W, "docs/copy.md", open(os.path.join(W, "docs/src.md")).read() + "ran in %s\n" % F_HOME)
    t.write(W, "docs/src.md", open(os.path.join(W, "docs/src.md")).read().replace("line 9 ", "line nine "))
    t.g(W, "add", "-A")
    t.check("(placed) git reads the new file as a copy of the edited source",
            re.search(r"^C\d+\tdocs/src.md\tdocs/copy.md$", t.g(W, "diff", "--cached", "-M", "-C", "--name-status"),
                      re.M))
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.check("staged: a copy whose source is edited is read, its line a real hit (not an input error)",
            rc == 3 and "P4-path docs/copy.md:11" in body, str(rc))
    t.g(W, "commit", "-q", "-m", "docs: a copy\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range (the scan's --commit form): a copy whose source is edited is read, its line a real hit",
            re.search(r"^r4\s+FAIL", body, re.M) and "stop: P4-path docs/copy.md:11 " in body, str(rc))
    reset()
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    tmpl = os.path.join(t.tmp, "template-msg.txt")
    open(tmpl, "w").write("docs: a note\n\nOne line.\n\n" + co + "# Changes to be committed:\n#\tnew file:   %s\n"
                          % F_HOME)
    rc, body, _ = t.stage(["staged", "--msg", tmpl, "--lint", "never"] + R, hook_ed)
    t.check("staged: an edited message under git's default cleanup: its comment lines are not scanned", rc in (0, 1),
            str(rc))
    rc, body, _ = t.stage(["staged", "--msg", tmpl, "--lint", "never"] + R, dict(hook_ed, GIT_EDITOR=":"))
    t.check("staged: an unedited message (-F, -m): its comment lines are scanned", rc == 3, str(rc))
    t.g(W, "config", "commit.cleanup", "verbatim")
    rc, body, _ = t.stage(["staged", "--msg", tmpl, "--lint", "never"] + R, hook_ed)
    t.check("staged: commit.cleanup=verbatim keeps comment lines: they are scanned", rc == 3, str(rc))
    t.g(W, "config", "--unset", "commit.cleanup")
    t.g(W, "config", "core.commentChar", ";")
    rc, body, _ = t.stage(["staged", "--msg", tmpl, "--lint", "never"] + R, hook_ed)
    t.check("staged: under core.commentChar=; a '#' line is message text: scanned", rc == 3, str(rc))
    semi = os.path.join(t.tmp, "semicolon-msg.txt")
    open(semi, "w").write("docs: a note\n\nOne line.\n\n" + co + "; ran in %s\n" % F_HOME)
    t.g(W, "config", "--unset", "core.commentChar")
    t.g(W, "config", "core.commentChar", "#")
    t.g(W, "config", "core.commentString", ";")
    rc, body, _ = t.stage(["staged", "--msg", semi, "--lint", "never"] + R, hook_ed)
    t.check("staged: core.commentString set after core.commentChar wins: its ';' line is not scanned", rc in (0, 1),
            str(rc))
    t.g(W, "config", "--unset", "core.commentChar")
    t.g(W, "config", "--unset", "core.commentString")
    crmsg = os.path.join(t.tmp, "lone-cr-msg.txt")
    open(crmsg, "wb").write(("docs: a note\n\nRan it.\r# in %s\n\n" % F_HOME + co).encode())
    rc, body, _ = t.stage(["staged", "--msg", crmsg, "--lint", "never"] + R, hook_ed)
    t.check("staged: an edited message's lone CR starts no line: `x\\r# <home path>` is kept whole and scanned",
            rc == 3, str(rc))
    hook_noed = {"GIT_INDEX_FILE": os.path.join(W, ".git", "index")}
    rc, body, _ = t.stage(["staged", "--msg", tmpl, "--lint", "never"] + R, hook_noed)
    t.check("staged: in git's hook with GIT_EDITOR unset (an editor from core.editor ran): edited, comment lines "
            "not scanned", rc in (0, 1), str(rc))
    rc, body, _ = t.stage(["staged", "--msg", verbose, "--lint", "never"] + R, hook_noed)
    t.check("staged: in git's hook with GIT_EDITOR unset: nothing below git's cut line is scanned", rc in (0, 1),
            str(rc))
    # What git itself puts in the commit-msg hook's GIT_EDITOR, measured on this machine's git
    gm, gh_ = os.path.join(t.tmp, "git-editor-env"), os.path.join(t.tmp, "git-editor-hooks")
    os.makedirs(gh_)
    elog = os.path.join(t.tmp, "git-editor-log")
    open(os.path.join(gh_, "commit-msg"), "w").write('#!/bin/sh\necho "${GIT_EDITOR-<unset>}" > "%s"\n' % elog)
    ed = os.path.join(t.tmp, "git-editor-ed.sh")
    open(ed, "w").write("#!/bin/sh\nprintf 'docs: edited\\n' > \"$1\"\n")
    for f in (os.path.join(gh_, "commit-msg"), ed):
        os.chmod(f, 0o755)
    run(["git", "init", "-q", "-b", "main", gm])

    def gx(*args):
        if os.path.exists(elog):
            os.remove(elog)
        t.g(gm, "-c", "core.hooksPath=" + gh_, "-c", "core.editor=false", *args)
        return open(elog).read().strip() if os.path.exists(elog) else "(hook not run)"

    def gq(*args):
        return t.g(gm, *args)

    t.write(gm, "a", "a\n")
    gq("add", "-A")
    got = {"-m": gx("commit", "-q", "-m", "base")}
    t.write(gm, "a", "a\nb\n")
    gq("add", "-A")
    open(os.path.join(t.tmp, "gx-msg"), "w").write("docs: f\n")
    got["-F"] = gx("commit", "-q", "-F", os.path.join(t.tmp, "gx-msg"))
    got["--amend --no-edit"] = gx("commit", "-q", "--amend", "--no-edit")
    got["-C HEAD"] = gx("commit", "-q", "--allow-empty", "-C", "HEAD")
    gq("checkout", "-q", "-b", "s")
    t.write(gm, "s", "s\n")
    gq("add", "-A")
    gq("commit", "-q", "-m", "s")
    gq("checkout", "-q", "main")
    t.write(gm, "a", "a\nb\nc\n")
    gq("add", "-A")
    gq("commit", "-q", "-m", "c")
    got["merge --no-edit"] = gx("merge", "-q", "--no-ff", "--no-edit", "s")
    for k, v in got.items():
        t.check("git sets GIT_EDITOR=: for the commit-msg hook when no editor runs: commit %s" % k, v == ":", v)
    gq("checkout", "-q", "-b", "s2")
    t.write(gm, "t", "t\n")
    gq("add", "-A")
    gq("commit", "-q", "-m", "t")
    pick = gq("rev-parse", "HEAD")
    gq("checkout", "-q", "main")
    v = gx("cherry-pick", pick)
    t.check("git runs no commit-msg hook on cherry-pick (rule 7 never sees it; range does)", v == "(hook not run)", v)
    v = gx("revert", "--no-edit", "HEAD")
    t.check("git runs no commit-msg hook on revert --no-edit (rule 7 never sees it; range does)",
            v == "(hook not run)", v)
    v = gx("-c", "core.editor=" + ed, "commit", "-q", "--allow-empty")
    t.check("git leaves GIT_EDITOR unset for the commit-msg hook when core.editor's editor runs", v == "<unset>", v)
    reset()
    # an edit to a file in a folder: with no prefix, `apply -p1` would look for named-tests.md at the top
    t.write(W, "docs/named-tests.md", open(os.path.join(W, "docs/named-tests.md")).read() + "One more line.\n")
    t.g(W, "add", "-A")
    t.g(W, "config", "diff.noprefix", "true")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.expect("staged under diff.noprefix: an edit in a folder applies in the throwaway clone", body, "rM", ("PASS",))
    t.check("staged under diff.noprefix: exit 0 or 1", rc in (0, 1), str(rc))
    reset()
    t.write(W, "docs/decisions/pending/np.md", "| Id | Date | Decision |\n|---|---|---|\n| %snoprefix-row-1 | "
            "2026-01-01 | A row with no section. |\n" % F_RR)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a ledger row\n\n" + co)
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit under diff.noprefix: a ledger row with no ### section is read (rL FAIL)", body, "rL", ("FAIL",))
    # range diffs in its throwaway clone, which a global diff.noprefix reaches (the repo's own config does not)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R, {"GIT_CONFIG_COUNT": "1",
                                                                 "GIT_CONFIG_KEY_0": "diff.noprefix",
                                                                 "GIT_CONFIG_VALUE_0": "true"})
    t.expect("range under a global diff.noprefix: a ledger row with no ### section is read (rL FAIL)", body, "rL",
             ("FAIL",))
    t.g(W, "config", "--unset", "diff.noprefix")
    reset()
    # a crash of the merge's scanner is reported as a crash (its exit to the hook stays 2)
    t.write(W, "scripts/check-disclosure.py", "raise RuntimeError('a planted crash')\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "chore: a scanner that crashes\n\n" + co)
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.check("staged: a scanner crash says 'the scanner crashed', never that it refused its input",
            "the scanner crashed (exit 1, no report)" in body and "refused its input" not in body, str(rc))
    t.check("staged: a scanner crash's exit stays 2", rc == 2, str(rc))
    reset()
    gi = os.path.join(HERE, "..", ".gitignore")
    rc_ci = run(["git", "-C", W, "-c", "core.excludesFile=" + gi, "check-ignore", "--no-index", "-q",
                 "checks-reports/staged-x-1.txt"])[0]
    t.check("public mode's ./checks-reports/ is ignored by this tree's .gitignore", rc_ci == 0, str(rc_ci))
    # a merge in progress
    t.g(W, "checkout", "-q", "-b", "side", t.main)
    t.write(W, "docs/side.md", "side\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "side\n\n" + co)
    t.g(W, "checkout", "-q", "feature")
    t.g(W, "merge", "-q", "--no-ff", "--no-commit", "side")
    rc, body, _ = t.stage(["staged", "--msg", msg] + R)
    t.expect("staged plant: a merge in progress reads one line", body, "rG", ("N/A",))
    t.check("staged plant: a merge in progress is exit 0", rc == 0 and "r4 " not in body, str(rc))
    t.g(W, "merge", "--abort")

    # --- slice 0's per-row plants: one message and patch carrying one failure per row
    t.write(W, "docs/note.md", "Reach it at %s on the lab net.\n" % ("10." + "11.12.13"))
    t.g(W, "add", "-A")
    planted = os.path.join(t.tmp, "planted-msg.txt")
    open(planted, "w").write(
        "docs: planted failures\n\nSee `docs/no-such-file-planted.md` for it;\n"
        "it rests on %sbody-named-1 and run 20000101-000000Z-1-000009 proves it.\n" % F_RR
        + "".join("filler line %d\n" % i for i in range(45)) + "\nRuling: %sno-such-ruling-planted-1\n" % F_RR + co)
    accepted = os.path.join(t.tmp, "accepted.txt")
    open(accepted, "w").write("docs: an earlier wording\n")
    census = os.path.join(t.tmp, "census.md")
    open(census, "w").write("## 3. Files\n\n| # | file |\n|---|---|\n| 1 | docs/note.md |\n")
    t.g(W, "config", "proxenos.checks.census", census)
    rc, body, _ = t.stage(["staged", "--msg", planted, "--lint", "never", "--approved-msg-sha256", "0" * 64,
                           "--accepted-copy", accepted] + R)
    for rid, want, what in (("r1", ("FAIL",), "approved hash differs"),
                            ("r2", ("FAIL",), "Ruling trailer before Co-Authored-By"),
                            ("r3", ("JUDGE",), "a backticked path that does not exist"),
                            ("r6", ("FAIL",), "a Ruling trailer with no ledger row"),
                            ("r7", ("JUDGE",), "a body-named ruling id with no trailer"),
                            ("r10", ("FAIL",), "a census file changed"),
                            ("r13", ("FAIL",), "a cited run with no meta.json"),
                            ("r14", ("FAIL",), "a private address in an added line"),
                            ("r15", ("JUDGE",), "differs from the accepted copy"),
                            ("r19", ("JUDGE",), "a body over 40 lines")):
        t.expect("staged plant: " + what, body, rid, want)
    t.check("staged plant: a refused address is a real hit (exit 3)", rc == 3, str(rc))
    t.g(W, "config", "--unset", "proxenos.checks.census")
    reset()
    rc, body, _ = t.stage(["range", "--repo", W, "--remote-url", os.path.join(t.tmp, "no-such-remote")])
    t.expect("range plant: the fetch of the base fails", body, "rM", ("FAIL",))
    if not t.real:
        # the drift case: the lint passes on the branch's tree and fails on its merge with main
        t.write(t.remote, "LINT-RULE", "main's new rule\n")
        t.g(t.remote, "add", "-A")
        t.g(t.remote, "commit", "-q", "-m", "main adds a lint rule\n\n" + co)
        t.write(W, "LINT-BAD", "the branch breaks it\n")
        t.g(W, "add", "-A")
        t.g(W, "commit", "-q", "-m", "docs: breaks main's rule\n\n" + co)
        rc, body, _ = t.stage(["range"] + R)
        t.expect("range plant: a lint that passes on the branch fails on the merge (judged on the merge)", body, "r8",
                 ("FAIL",))
        t.g(t.remote, "reset", "-q", "--hard", t.main)
        t.g(W, "fetch", "-q", "origin")
        reset()
    t.write(W, "tools/tracker/README.md", "planted\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: planted range\n\nRuling: %sno-such-ruling-planted-2\n" % F_RR + co)
    rc, body, _ = t.stage(["range"] + R)
    for rid, want, what in (("rS", ("FAIL",), "an unsigned commit"), ("rX", ("JUDGE",), "tools/tracker/ changed"),
                            ("r2", ("FAIL",), "a bad trailer order, stored")):
        t.expect("range plant: " + what, body, rid, want)
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit plant: an unsigned commit", body, "r11", ("FAIL",))
    t.expect("commit plant: a bad trailer order, stored", body, "r2", ("FAIL",))
    reset()

    # --- the base: a branch cut from a second base whose merge with main conflicts
    t.g(t.remote, "checkout", "-q", "-b", "beta", t.main)
    t.write(t.remote, "docs/conflict.md", "beta's line\n")
    t.write(t.remote, "docs/beta-only.md", "a beta commit\n")
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "beta\n\n" + co)
    beta = t.g(t.remote, "rev-parse", "HEAD")
    t.g(t.remote, "checkout", "-q", "main")
    t.write(t.remote, "docs/conflict.md", "main's line\n")
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "main moves\n\n" + co)
    main2 = t.g(t.remote, "rev-parse", "HEAD")
    t.g(W, "fetch", "-q", "origin")
    t.g(W, "checkout", "-q", "-B", "on-beta", beta)
    t.write(W, "docs/on-beta.md", "work on beta\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: on beta\n\n" + co)
    rc, body, _ = t.stage(["range", "--base", "beta"] + R)
    t.expect("base: a branch on its own base merges and reads PASS", body, "rM", ("PASS",))
    t.check("base: the header names the base beta", "base beta at %s" % beta in body)
    t.check("base: range's commit set excludes the base's own commits", "1 commit(s) in" in body)
    rc, body, _ = t.stage(["range", "--base", "beta"] + R, {"FAKE_BASE": ""})
    rc, body, _ = t.stage(["range"] + R, {"FAKE_BASE": "beta"})
    t.check("base: with no --base, the PR's base branch is found and used", "PR #1's base branch" in body and
            "base beta at" in body)
    rc, body, _ = t.stage(["range", "--base", "main"] + R)
    t.expect("base: the same branch merged with main conflicts", body, "rM", ("FAIL",))
    t.g(t.remote, "reset", "-q", "--hard", t.main)
    t.g(W, "fetch", "-q", "origin")
    t.g(W, "checkout", "-q", "-B", "feature", t.main)
    del main2

    # --- range: a uuid (P2) in a file and in a message is listed as a JUDGE line, never a stop
    t.write(W, "docs/uuid.md", "attachment %s\n" % F_UUID)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a uuid line\n\nThe video is attachment %s.\n\n" % F_UUID + co)
    rc, body, out = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a uuid in a file and in a message is a JUDGE line, not a stop", body, "r4", ("JUDGE",))
    t.check("range: both uuid lines are listed", sum(1 for l in t.row_lines(body, "r4") if "P2-uuid" in l) == 2)
    reset()

    # --- range: answered stops and waivers
    t.write(W, "docs/stop.md", "see %srules/absent.md\n" % F_CL)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a stop line\n\n" + co)
    rc, body, out = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: an unanswered stop line fails", body, "r4", ("FAIL",))
    first = re.search(r"^sha256 ([0-9a-f]{64})", out, re.M)
    key = re.search(r"^K\tP4-path\tdocs/stop.md\t([0-9a-f]{64})$", body, re.M)
    t.check("range: the report carries the stop's key (class, place, line hash)", key)
    h = key.group(1) if key else "0" * 64
    open(os.path.join(t.reports, "answered.txt"), "w").write("%s %stest-row-1\n" % (first.group(1) if first else "",
                                                                                    F_RR))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a stop answered by a listed report passes", body, "r4", ("PASS",))
    t.write(W, "docs/stop2.md", "and %srules/other.md\n" % F_CL)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a second stop line\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a NEW stop line beside an answered one fails", body, "r4", ("FAIL",))
    open(os.path.join(t.reports, "answered.txt"), "w").write("%s x\n" % (first.group(1) if first else ""))
    t.g(W, "reset", "-q", "--hard", "HEAD~1")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: an answered.txt line whose id is no ruling answers nothing", body, "r4", ("FAIL",))
    t.expect("range: and is itself a problem", body, "rW", ("FAIL",))
    open(os.path.join(t.reports, "answered.txt"), "w").write("%s %sno-row-here-1\n" % (first.group(1) if first
                                                                                        else "", F_RR))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: an answered.txt line whose well-formed id has no ledger row: r4 fails", body, "r4", ("FAIL",))
    t.check("range: an answered.txt line whose well-formed id has no ledger row answers nothing",
            any(l.strip().startswith("stop: P4-path docs/stop.md:1") for l in t.row_lines(body, "r4")), str(rc))
    t.expect("range: and rW fails", body, "rW", ("FAIL",))
    t.check("range: rW names the missing ledger row",
            "answered.txt: %sno-row-here-1 has no ledger row in the merge" % F_RR in body)
    t.write(W, "docs/stop2.md", "and %srules/other.md\n" % F_CL)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a second stop line\n\n" + co)
    os.remove(os.path.join(t.reports, "answered.txt"))
    t.g(W, "reset", "-q", "--hard", "HEAD~1")
    t.write(W, "docs/decisions/answered/feature.tsv", "P4-path\tdocs/stop.md\t%s\t%stest-row-1\n" % (h, F_RR))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: the answered line\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a stop answered in the tracked file passes", body, "r4", ("PASS",))
    rc, body2, _ = t.stage(["range", "--head", t.g(W, "rev-parse", "HEAD")] + R)
    t.expect("range --head at the branch's tip, no --branch: the branch's answered file is read", body2, "r4",
             ("PASS",))
    t.expect("range: a waiver the range adds is its own verdict", body, "rW", ("WAIVERS",))
    t.check("range: a section lists the added waiver", "## Waivers added by this range: 1" in body)
    vr = Report("x")
    vr.row("r4", "t", "PASS")
    vr.row("rW", "t", "WAIVERS", ["waiver: one"])
    t.check("range: a report whose worst row is WAIVERS reads WAIVERS ADDED: n, not PASS",
            vr.verdict() == "WAIVERS ADDED: 1", vr.verdict())
    t.g(W, "config", "proxenos.privatePatterns", "required")
    open(os.path.join(t.tmp, "list.tsv"), "w").write("PZ-x\tzebrafish\tjudge\n")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R, {"PROXENOS_DISCLOSURE_PATTERNS":
                                                                 os.path.join(t.tmp, "list.tsv")})
    t.expect("range, required clone: a waiver no listed report answered is a stop", body, "rW", ("FAIL",))
    t.g(W, "config", "--unset", "proxenos.privatePatterns")
    t.write(W, "docs/decisions/answered/feature.tsv", "P4-path\tdocs/stop.md\t%s\t%sno-such-row-1\n" % (h, F_RR))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: an answered line naming no row\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: an answered line whose ruling has no row fails", body, "rW", ("FAIL",))
    t.expect("range: and does not answer the stop", body, "r4", ("FAIL",))
    t.check("range: and the stop's own line stays a stop, not answered",
            any(l.strip().startswith("stop: P4-path docs/stop.md:1") for l in t.row_lines(body, "r4")) and
            not any("answered by" in l and "P4-path docs/stop.md:1" in l for l in t.row_lines(body, "r4")))
    # a waiver already on the base is not reported as added
    reset()
    t.write(t.remote, "docs/decisions/answered/feature.tsv", "P4-path\tdocs/stop.md\t%s\t%stest-row-1\n" % (h, F_RR))
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "docs: an answered line on the base\n\n" + co)
    t.g(W, "fetch", "-q", "origin")
    t.g(W, "reset", "-q", "--hard", "origin/main")
    t.write(W, "docs/stop.md", "see %srules/absent.md\n" % F_CL)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: the stop line again\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a waiver already on the base passes the stop", body, "r4", ("PASS",))
    t.expect("range: and is not reported as added", body, "rW", ("PASS",))
    t.g(t.remote, "reset", "-q", "--hard", t.main)
    t.g(W, "fetch", "-q", "origin")
    reset()

    # --- range: each commit's own added lines go to the address check
    addr = "10." + "11.12.13"
    t.write(W, "docs/note.md", "Reach it at %s on the lab net.\n" % addr)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: adds an address\n\n" + co)
    t.write(W, "docs/note.md", "Reach it on the lab net.\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: removes it\n\n" + co)
    t.check("(placed) the range's net diff holds no address", addr not in t.g(W, "diff", t.main, "HEAD"))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: an address one commit adds and a later one removes fails the address check", body, "r14",
             ("FAIL",))
    reset()
    t.g(W, "checkout", "-q", "--orphan", "rootline")
    t.g(W, "rm", "-q", "-rf", ".")
    t.write(W, "docs/root-only.md", "Reach it at %s on the lab net.\n" % addr)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a root commit with an address\n\n" + co)
    t.write(W, "docs/root-only.md", "Reach it on the lab net.\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: removes it\n\n" + co)
    t.g(W, "checkout", "-q", "-f", "feature")
    t.g(W, "merge", "-q", "--no-edit", "--allow-unrelated-histories", "rootline")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a root commit merged in has its own added lines address-checked", body, "r14", ("FAIL",))
    reset()
    # an evil merge: the merge itself adds a line neither parent has, and a later commit removes it
    t.g(W, "checkout", "-q", "-b", "side3", t.main)
    t.write(W, "docs/s3.md", "s3\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "side three\n\n" + co)
    t.g(W, "checkout", "-q", "feature")
    t.g(W, "merge", "-q", "--no-ff", "--no-commit", "side3")
    t.write(W, "docs/s3.md", "s3\nReach it at %s on the lab net.\n" % addr)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "--no-edit")
    t.write(W, "docs/s3.md", "s3\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: removes it\n\n" + co)
    t.check("(placed) the range's net diff holds no address", addr not in t.g(W, "diff", t.main, "HEAD"))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a line an evil merge adds and a later commit removes fails the address check", body, "r14",
             ("FAIL",))
    reset()
    # the address check's input: a binary section carries full-length blob ids (the check reads blobs by them)
    def addr_input(out):
        m = re.search(r"report (\S+)", out)
        f = os.path.join(m.group(1)[:-4] + ".raw", "address-check.diff") if m else ""
        return open(f, "rb").read().decode(errors="replace") if f and os.path.isfile(f) else ""

    full = r"^index [0-9a-f]{40}\.\.[0-9a-f]{40}( |$)"
    with open(os.path.join(W, "docs/img.bin"), "wb") as f:
        f.write(b"\x00\x01img\x00\n")
    t.g(W, "add", "-A")
    rc, body, out = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    d = addr_input(out)
    t.check("staged: the address check's input has the binary's section with full-length blob ids",
            "Binary files /dev/null and b/docs/img.bin differ" in d and re.search(full, d, re.M), d[:80].replace("\n", " | "))
    reset()
    t.g(W, "checkout", "-q", "-b", "side4", t.main)
    t.write(W, "docs/s4.md", "s4\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "side four\n\n" + co)
    t.g(W, "checkout", "-q", "feature")
    t.g(W, "merge", "-q", "--no-ff", "--no-commit", "side4")
    with open(os.path.join(W, "docs/evil.bin"), "wb") as f:
        f.write(b"\x00\x02evil\x00\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "--no-edit")
    t.g(W, "rm", "-q", "docs/evil.bin")
    t.g(W, "commit", "-q", "-m", "docs: removes it\n\n" + co)
    rc, body, out = t.stage(["range", "--branch", "feature"] + R)
    d = addr_input(out)
    sec = d.split("diff --git a/docs/evil.bin b/docs/evil.bin\n", 1)[-1].split("diff --git", 1)[0] \
        if "diff --git a/docs/evil.bin b/docs/evil.bin\n" in d else ""
    t.check("range: a binary an evil merge adds (a later commit removes) reaches the address check as a section with full-length blob ids",
            "Binary files /dev/null and b/docs/evil.bin differ" in sec and re.search(full, sec, re.M), d[-120:].replace("\n", " | "))
    reset()
    # the range stage reads each stored message whole: a comment-led line kept by --cleanup=verbatim is scanned
    t.write(W, "docs/note.md", "A note.\n")
    t.g(W, "add", "-A")
    vmsg = os.path.join(t.tmp, "verbatim-msg.txt")
    open(vmsg, "w").write("docs: a note\n\nOne line.\n# ran in %s\n\n" % F_HOME + co)
    t.g(W, "commit", "-q", "--cleanup=verbatim", "-F", vmsg)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: a stored message's comment-led home path (--cleanup=verbatim) is a stop in r4",
            re.search(r"^r4\s+FAIL", body, re.M) and re.search(r"stop: P4-path message of [0-9a-f]+", body), str(rc))
    reset()

    # --- range: trailers, tests added, splice claims
    t.write(W, "crates/x/src/lib.rs", "#[test]\nfn a_new_unnamed_case() {}\n\n#[test]\nfn a_named_case() {}\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "test: two cases\n\nThe splice of `a_named_case` ran as 20000101-000000Z-1-000001 "
        "and `a_new_unnamed_case` as 20000101-000000Z-1-000002.\n\n" + co +
        "Re-verified: T0 two words — splice 20000101-000000Z-1-000001 at %s\n" % t.main[:12])
    for rid, sel in (("20000101-000000Z-1-000001", "a_named_case"), ("20000101-000000Z-1-000002", "other_case")):
        d = os.path.join(W, ".panoptest", "runs", rid)
        os.makedirs(d, exist_ok=True)
        json.dump({"run_id": rid, "target": {"argv": ["cargo", "nextest", "run", "-E", "test(=%s)" % sel]},
                   "context": {"git": {"head": t.main, "dirty": True}},
                   "verdict": {"kind": "met", "counts": {"tests": {"run": 1}}}}, open(os.path.join(d, "meta.json"), "w"))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a trailer evidence.mjs refuses (a multi-word pin) is a stop", body, "r12", ("FAIL",))
    t.check("range: the refusal says touched will not honour it", "touched will not honour this trailer" in body)
    t.expect("range: a test fn added that no record names", body, "r20", ("JUDGE",))
    t.check("range: r20 names the unnamed fn and not the named one", "a_new_unnamed_case" in body.split("r20 ", 1)[-1]
            .split("\nr21", 1)[0] and "a_named_case" not in body.split("r20 ", 1)[-1].split("\nr21", 1)[0])
    t.expect("range: a splice claim the run does not show", body, "r21", ("JUDGE",))
    t.check("range: r21 names the claim its run lacks, not the one it shows",
            "does not show a_new_unnamed_case" in body and "does not show a_named_case" not in body)
    t.g(W, "commit", "-q", "--amend", "-m", "test: two cases\n\n" + co +
        "Re-verified: T0 a_named_case — operator ruling \u0662\u0660\u0662\u0666-\u0661\u0662-\u0660\u0664\n")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: a ruling date in non-ASCII digits is refused as touched refuses it",
            "touched will not honour this trailer" in body)
    t.g(W, "commit", "-q", "--amend", "-m", "test: two cases\n\n" + co + "Re-verified: T0\u2014splice p \u2014 mechanical: x\n")
    rc, body, err = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: a record token holding an em dash reads as the grammar does (mechanical): r12 PASS, no crash",
            rc in (0, 1) and re.search(r"^r12\s+PASS", body, re.M) and "Traceback" not in err, str(rc))
    t.g(W, "commit", "-q", "--amend", "-m", "test: two cases\n\n" + co +
        "Re-verified: T0 \u2014 \u2014 splice 20000101-000000Z-1-000001 at deadbee\n")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: a pin token that is an em dash still has its splice sha checked (r12 FAIL, it does not resolve)",
            re.search(r"^r12\s+FAIL", body, re.M) and "at deadbee does not resolve" in body)
    t.g(W, "commit", "-q", "--amend", "-m", "test: two cases\n\n" + co +
        "Re-verified: T0 a_named_case — splice 20000101-000000Z-1-000001 at %s\n" % t.main[:12])
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: a well-formed trailer is not refused by the grammar",
            "touched will not honour" not in body and re.search(r"^r12\s+(FAIL|JUDGE|PASS)", body, re.M))
    rc, body, _ = t.stage(["range", "--branch", "feature", "--public"] + R)
    t.expect("range public mode: the run-store row is local-only", body, "r21", ("N/A",))
    reset()
    t.write(W, ":(glob)zz.rs", "#[test]\nfn a_magic_named_case() {}\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "test: a case in a file named like pathspec magic\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.check("range: r20 reads a test fn in a file named like pathspec magic (:(glob)zz.rs)",
            "a_magic_named_case" in body.split("r20 ", 1)[-1].split("\nr21", 1)[0])
    reset()

    # --- range, main ahead of the fork: what only main did since is not the branch's change; what the branch did is
    def lines(first, last):
        return "%s\n%s%s\n" % (first, "kept\n" * 8, last)

    def add_three(repo, tag):
        t.write(repo, "docs/at-%s.md" % tag, "Reach it at %s on the lab net.\n" % addr)
        t.write(repo, "docs/decisions/pending/zz-%s.md" % tag, "| Id | Date | Decision |\n|---|---|---|\n| %s%s-row-1 "
                "| 2026-01-01 | A row with no section. |\n" % (F_RR, tag))
        t.write(repo, "crates/x/src/%s.rs" % tag, "#[test]\nfn a_case_of_%s() {}\n" % tag)

    listed = ("docs/listed.md", "tools/tracker/listed.md")
    census = os.path.join(t.tmp, "census-range.md")
    accented = ("docs/n\xe9.md", "tools/tracker/n\xe9.md")
    open(census, "w", encoding="utf-8").write("## 3. Files\n\n| # | file |\n|---|---|\n| 1 | docs/listed.md |\n"
                                              "| 2 | %s |\n" % accented[0])
    t.g(W, "config", "proxenos.checks.census", census)
    add_three(t.remote, "main")
    for rel in listed:
        t.write(t.remote, rel, lines("one", "two"))
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "docs: main before the fork\n\n" + co)
    t.g(W, "fetch", "-q", "origin")
    fork = t.g(W, "rev-parse", "origin/main")
    t.g(t.remote, "rm", "-q", "docs/at-main.md", "docs/decisions/pending/zz-main.md", "crates/x/src/main.rs")
    for rel in listed:
        t.write(t.remote, rel, lines("one", "two, changed by main"))
    t.g(t.remote, "add", "-A")
    t.g(t.remote, "commit", "-q", "-m", "docs: main after the fork\n\n" + co)
    reset(fork)
    t.write(W, "docs/quiet.md", "A note.\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a note\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    for rid, want, what in (("rX", "PASS", "a file of the checks changed"), ("r10", "PASS", "a census file changed"),
                            ("r14", "PASS", "an address line removed"), ("rL", "N/A", "a ledger row removed"),
                            ("r20", "N/A", "a test removed")):
        t.expect("range, main ahead: %s only on main is not the branch's" % what, body, rid, (want,))
    t.check("range, main ahead: the header names the merge base, not only the base's tip",
            "changes read from the merge base %s;" % fork[:12] in body)
    reset(fork)
    add_three(W, "branch")
    for rel in listed:
        t.write(W, rel, lines("one, changed by the branch", "two"))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: the branch's own\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    for rid, want, what in (("rX", "JUDGE", "a file of the checks changed"), ("r10", "FAIL", "a census file changed"),
                            ("r14", "FAIL", "an address line added"), ("rL", "FAIL", "a ledger row added"),
                            ("r20", "JUDGE", "a test added")):
        t.expect("range, main ahead: %s by the branch is still read" % what, body, rid, (want,))
    for what, change in (("moves away", lambda i, rel: t.g(W, "mv", rel, "docs/moved-%d.md" % i)),
                         ("adds under a non-ASCII name", lambda i, rel: t.write(W, accented[i], "a\n"))):
        reset(fork)
        for i, rel in enumerate(listed):
            change(i, rel)
        t.g(W, "add", "-A")
        t.g(W, "commit", "-q", "-m", "docs: two files\n\n" + co)
        rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
        t.expect("range: a census file the branch %s is a FLAG" % what, body, "r10", ("FAIL",))
        t.expect("range: a file of the checks the branch %s is a self-change" % what, body, "rX", ("JUDGE",))
    # no merge base: git refuses such a merge (rM), so the answer is planted
    asked, out = Trial.merge_base, io.StringIO()
    Trial.merge_base = lambda self, head: None
    try:
        with contextlib.redirect_stdout(out):
            rc = stage_range(parser().parse_args(["range", "--base", "main", "--out-dir", t.reports] + R))
    finally:
        Trial.merge_base = asked
    body = open(re.search(r"report (\S+)", out.getvalue()).group(1)).read()
    t.expect("range: no merge base fails", body, "rB", ("FAIL",))
    t.check("range: no merge base ends the report: exit 1, and no row read from an empty change",
            rc == 1 and not re.search(r"^(rX|r10|r14|rL|r20)\s", body, re.M), str(rc))
    # several merge bases: main merged the branch's first commit, the branch merged the main before that and then
    # undid its first commit, so read from that main the branch changes nothing
    after = t.g(t.remote, "rev-parse", "HEAD")
    reset(fork)
    t.write(W, listed[1], lines("one, changed by the branch", "two"))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: the branch's first\n\n" + co)
    t.g(t.remote, "fetch", "-q", W, "HEAD")
    t.g(t.remote, "merge", "-q", "--no-ff", "--no-edit", "FETCH_HEAD")
    t.g(W, "fetch", "-q", "origin")
    t.g(W, "merge", "-q", "--no-ff", "--no-edit", after)
    t.write(W, listed[1], lines("one", "two, changed by main"))
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: undoes the first\n\n" + co)
    t.check("(placed) two merge bases, and read from one of them the branch changes nothing",
            len(t.g(W, "merge-base", "--all", "HEAD", "origin/main").split()) == 2
            and not t.g(W, "diff", after, "HEAD"))
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: several merge bases fail", body, "rB", ("FAIL",))
    t.check("range: several merge bases end the report: exit 1, and no row read from one of them",
            rc == 1 and not re.search(r"^(rX|r10|r14|rL|r20)\s", body, re.M), str(rc))
    t.g(W, "config", "--unset", "proxenos.checks.census")
    t.g(t.remote, "reset", "-q", "--hard", t.main)
    t.g(W, "fetch", "-q", "origin")
    reset()

    # --- names: a file moved away, a non-ASCII name and a line break in a name, in each stage that reads names
    moved, accented = "docs/moved-away.md", "docs/n\xe9.md"
    census = os.path.join(t.tmp, "census-names.md")
    open(census, "w", encoding="utf-8").write("## 3. Files\n\n| # | file |\n|---|---|\n| 1 | %s |\n| 2 | %s |\n" % (
        moved, accented))
    t.g(W, "config", "proxenos.checks.census", census)

    def commit_all(subject, trailer=""):
        t.g(W, "add", "-A")
        t.g(W, "commit", "-q", "-m", subject + "\n\n" + co + trailer)

    t.write(W, moved, "one\ntwo\nthree\n")
    t.write(W, "crates/x/src/moved.rs", "fn one() {}\nfn two() {}\nfn three() {}\n")
    commit_all("docs: two files")
    first = t.g(W, "rev-parse", "HEAD")
    trailer = "Re-verified: T0 a_named_case — splice 20000101-000000Z-1-000001 at %s\n" % first[:12]
    t.g(W, "mv", "crates/x/src/moved.rs", "docs/moved.rs")
    commit_all("docs: moves code into docs", trailer)
    rc, body, _ = t.stage(["range", "--branch", "feature", "--public"] + R)
    t.expect("range: code moved into docs/ after a splice is for the reader", body, "r12", ("JUDGE",))
    t.check("range: r12 names the moved file's old path",
            any(l.endswith(": crates/x/src/moved.rs") for l in t.row_lines(body, "r12")))
    reset(first)
    t.write(W, accented, "a\n")
    commit_all("docs: a non-ASCII name", trailer)
    rc, body, _ = t.stage(["range", "--branch", "feature", "--public"] + R)
    t.expect("range: a non-ASCII name in docs/ is not outside docs/", body, "r12", ("PASS",))
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit: a census file with a non-ASCII name is a FLAG", body, "r10", ("FAIL",))
    reset(first)
    t.g(W, "mv", moved, "crates/x/moved-away.md")
    rc, body, _ = t.stage(["staged", "--msg", msg] + R)
    t.expect("staged: a census file the commit moves away is a FLAG", body, "r10", ("FAIL",))
    t.expect("staged: a file moved out of docs/ runs the tracker lint (auto)", body, "r8", ("PASS", "FAIL"))
    reset(first)
    t.write(W, "docs/decisions/pending/n\xe9.md", "| Id | Date | Decision |\n|---|---|---|\n| %saccented-row-1 | "
            "2026-01-01 | A row with no section. |\n" % F_RR)
    t.g(W, "add", "-A")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.expect("staged: a ledger row in a file with a non-ASCII name is read", body, "rL", ("FAIL",))
    commit_all("docs: a ledger row")
    for args in (["commit"], ["range", "--branch", "feature"]):
        rc, body, _ = t.stage(args + R)
        t.expect("%s: a ledger row in a file with a non-ASCII name is read" % args[0], body, "rL", ("FAIL",))
    reset(first)
    t.write(W, "docs/draft.md", "| Id | Date | Decision |\n|---|---|---|\n| %smoved-row-1 | 2026-01-01 | A row with no "
            "section. |\n" % F_RR)
    commit_all("docs: a draft")
    os.makedirs(os.path.join(W, "docs/decisions/pending"), exist_ok=True)
    t.g(W, "mv", "docs/draft.md", "docs/decisions/pending/draft.md")
    rc, body, _ = t.stage(["staged", "--msg", msg, "--lint", "never"] + R)
    t.expect("staged: a ledger row in a file moved into pending/ is read", body, "rL", ("FAIL",))
    commit_all("docs: moves the draft into pending")
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit: a ledger row in a file moved into pending/ is read", body, "rL", ("FAIL",))
    reset(first)
    t.write(W, "tools/tracker/x\nr10  PASS     census FLAG", "a\n")
    commit_all("chore: a line break in a name")
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("range: a file of the checks with a line break in its name is a self-change", body, "rX", ("JUDGE",))
    t.check("range: a line break in a name is printed escaped and writes no row of its own",
            "       tools/tracker/x\\nr10  PASS     census FLAG\n" in body
            and len(re.findall(r"^r10\s", body, re.M)) == 1)
    t.g(W, "config", "--unset", "proxenos.checks.census")
    t.g(W, "checkout", "-q", "--orphan", "own-history")
    commit_all("docs: a history of its own")
    rc, body, _ = t.stage(["range", "--branch", "own-history"] + R)
    t.expect("range: a head with no merge base fails", body, "rM", ("FAIL",))
    t.check("range: rM says there is no merge base, not that the merge conflicts",
            "have no merge base" in body and "conflicts" not in body and "merge the base first" not in body)
    t.g(W, "checkout", "-q", "-f", "feature")
    reset()

    # --- commit stage: approval inputs, the path list, a merge commit's tree
    t.write(W, "docs/a.md", "a\n")
    t.write(W, "docs/b.md", "b\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: two files\n\n" + co)
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit: no approval input makes no comparison, and says so", body, "r11a", ("N/A",))
    t.check("commit: the parent/signature row names only those", "parent, signature and not-an-amend" in body)
    patch = os.path.join(t.tmp, "approved.patch")
    open(patch, "w").write(t.g(W, "diff", "HEAD~1", "HEAD") + "\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", patch] + R)
    t.expect("commit: --approved-patch on the right commit passes (each path once)", body, "r11a", ("PASS",))
    more = os.path.join(t.tmp, "more.patch")
    open(more, "w").write(open(patch).read() + "diff --git a/docs/c.md b/docs/c.md\nnew file mode 100644\n"
                          "--- /dev/null\n+++ b/docs/c.md\n@@ -0,0 +1 @@\n+c\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", more] + R)
    t.expect("commit: a commit missing an approved path fails", body, "r11a", ("FAIL",))
    rootmore = os.path.join(t.tmp, "rootmore.patch")
    open(rootmore, "w").write(open(patch).read() + "diff --git a/root.md b/root.md\nnew file mode 100644\n"
                              "--- /dev/null\n+++ b/root.md\n@@ -0,0 +1 @@\n+r\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", rootmore] + R, cwd=os.path.join(W, "docs"))
    t.expect("commit: run from a subdirectory, a commit missing an approved path outside it fails", body, "r11a",
             ("FAIL",))
    fewer = os.path.join(t.tmp, "fewer.patch")
    open(fewer, "w").write(t.g(W, "diff", "HEAD~1", "HEAD", "--", "docs/a.md") + "\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", fewer] + R)
    t.expect("commit: a commit with a path more than approved fails", body, "r11a", ("FAIL",))
    t.write(W, "docs/sp ace.md", "s\n")
    t.write(W, "docs/n\u00e9.md", "n\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: a spaced and a quoted name\n\n" + co)
    spaced = os.path.join(t.tmp, "spaced.patch")
    open(spaced, "w").write(t.g(W, "diff", "HEAD~1", "HEAD") + "\n")
    t.check("(placed) git quotes the non-ASCII name in the patch", '"b/docs/n\\303\\251.md"' in open(spaced).read())
    rc, body, _ = t.stage(["commit", "--approved-patch", spaced] + R)
    t.expect("commit: --approved-patch with a spaced and a quoted name compares both paths", body, "r11a", ("PASS",))
    t.check("commit: the comparison names both paths",
            "docs/sp ace.md" in body and "docs/n\u00e9.md" in body)
    junk = os.path.join(t.tmp, "junk.patch")
    open(junk, "w").write("not a patch\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", junk] + R)
    t.expect("commit: --approved-patch from which no path is read fails, never N/A", body, "r11a", ("FAIL",))
    cut = os.path.join(t.tmp, "cut.patch")
    open(cut, "w").write("diff --git a/docs/c.md b/docs/c.md\nnew file mode 100644\n--- /dev/null\n+++ b/docs/c.md\n"
                         "@@ -0,0 +1,3 @@\n+c\n")
    rc, body, _ = t.stage(["commit", "--approved-patch", cut] + R)
    t.expect("commit: an --approved-patch git refuses (a truncated hunk) fails", body, "r11a", ("FAIL",))
    t.check("commit: and r11a carries git's own line, so a corrupt patch reads apart from an empty one",
            any(l.strip().startswith("git: ") and "corrupt patch" in l for l in t.row_lines(body, "r11a")),
            " | ".join(t.row_lines(body, "r11a")))
    t.g(W, "reset", "-q", "--hard", "HEAD~1")
    t.g(W, "checkout", "-q", "-b", "side2", t.main)
    t.write(W, "docs/s.md", "s\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "side two\n\n" + co)
    t.g(W, "checkout", "-q", "feature")
    t.g(W, "merge", "-q", "--no-ff", "--no-edit", "side2")
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit: a clean merge's tree equals merge-tree's", body, "rMT", ("PASS",))
    t.write(W, "docs/s.md", "s, changed in the merge\n")
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "--amend", "--no-edit")
    rc, body, _ = t.stage(["commit"] + R)
    t.expect("commit: a merge whose tree differs from merge-tree's goes to the reader", body, "rMT", ("JUDGE",))
    t.check("commit: rMT names the path", "docs/s.md" in body)
    reset()

    # --- post: check-only by default; --post posts once; replies and comments
    rhead = t.g(t.remote, "rev-parse", "main")
    bodyf = os.path.join(t.tmp, "body.md")
    open(bodyf, "w").write("## Summary\n\nA body for the test.\n")
    hb = sha256_file(bodyf)
    env = {"FAKE_HEAD": rhead, "CHECKS_THREADS": t.threads}
    P = ["post", "--pr", "1", "--file", bodyf, "--accepted-sha256", hb, "--head", rhead] + R
    t.gh_calls()
    rc, body, out = t.stage(P, env)
    t.check("post: a bare run makes no posting call", not t.gh_calls())
    t.check("post: a bare run's report line 1 is CHECK ONLY", body.startswith("MODE: CHECK ONLY (nothing posted)\n"))
    t.expect("post: a bare run's post row", body, "r18p", ("N/A",))
    rc, body, out = t.stage(P + ["--dry-run"], env)
    t.check("post --dry-run: no posting call, CHECK ONLY", not t.gh_calls() and body.startswith("MODE: CHECK ONLY"))
    rc, body, out = t.stage(P + ["--post", "--dry-run"], env)
    t.check("post --post --dry-run: exit 2", rc == 2, str(rc))
    rc, body, out = t.stage(P + ["--post"], env)
    calls = t.gh_calls()
    t.check("post --post: exactly one posting call", calls == ["POST edit"], ",".join(calls))
    t.check("post --post: report line 1 is POST", body.startswith("MODE: POST (posting asked)\n"))
    t.expect("post --post: posted and read back", body, "r18p", ("PASS",))
    rc, body, out = t.stage(P + ["--post"], dict(env, FAKE_EMPTY="1"))
    t.gh_calls()
    t.expect("post --post: an empty read-back is never a PASS", body, "r18p", ("FAIL",))
    t.check("post --post: the empty read-back is named an instrument error", "instrument error" in body)
    rc, body, out = t.stage(P + ["--post"], dict(env, FAKE_HEAD="0" * 40))
    t.check("post --post: a wrong head posts nothing", not t.gh_calls() and "an earlier row failed" in body)
    addrf = os.path.join(t.tmp, "addr.md")
    open(addrf, "w").write("Reach it at %s.\n" % ("192.168." + "1.5"))
    rc, body, out = t.stage(["post", "--pr", "1", "--file", addrf, "--accepted-sha256", sha256_file(addrf), "--head",
                             rhead, "--post"] + R, env)
    t.expect("post: a private address in the text fails the address check", body, "r14", ("FAIL",))
    t.check("post: and nothing is posted", not t.gh_calls())
    uuidf = os.path.join(t.tmp, "uuid.md")
    open(uuidf, "w").write("The demo video: attachment %s.\n" % F_UUID)
    rc, body, out = t.stage(["post", "--pr", "1", "--file", uuidf, "--accepted-sha256", sha256_file(uuidf), "--head",
                             rhead, "--post"] + R, env)
    t.expect("post: a uuid in the text is a JUDGE line, not a stop", body, "r4", ("JUDGE",))
    calls = t.gh_calls()
    t.check("post: the uuid line is listed, and the text is posted",
            any("P2-uuid" in l for l in t.row_lines(body, "r4")) and calls == ["POST edit"], ",".join(calls))
    homef = os.path.join(t.tmp, "home.md")
    open(homef, "w").write("Ran in %s today.\n" % F_HOME)
    rc, body, out = t.stage(["post", "--pr", "1", "--file", homef, "--accepted-sha256", sha256_file(homef), "--head",
                             rhead, "--post"] + R, env)
    t.expect("post: a home path in the text fails the scan (the uuid cases' control)", body, "r4", ("FAIL",))
    t.check("post: and the home-path text is not posted", not t.gh_calls())
    lead = os.path.join(t.tmp, "lead.md")
    open(lead, "w").write("**Fixed in `abc1234`.** done\n")
    rc, body, out = t.stage(["post", "--pr", "1", "--file", lead, "--accepted-sha256", sha256_file(lead), "--head",
                             rhead, "--reply", "555", "--fixed", rhead, "--post"] + R, env)
    t.check("post --reply: a file with a lead posts nothing", not t.gh_calls())
    t.expect("post --reply: a file with a lead fails its row", body, "rR", ("FAIL",))
    reply = os.path.join(t.tmp, "reply.md")
    open(reply, "w").write("the check now reads the base\n")
    RP = ["post", "--pr", "1", "--file", reply, "--accepted-sha256", sha256_file(reply), "--head", rhead,
          "--reply", "555", "--fixed", rhead, "--post"] + R
    rc, body, out = t.stage(RP, env)
    t.check("post --reply with a comment id: one posting call", t.gh_calls() == ["POST reply"])
    t.expect("post --reply with a comment id: read back by its own id, thread resolved", body, "r18p", ("PASS",))
    rc, body, out = t.stage(RP, dict(env, FAKE_RESOLVED="0"))
    t.gh_calls()
    t.expect("post --reply: a thread left unresolved fails", body, "r18p", ("FAIL",))
    CP = ["post", "--pr", "1", "--file", reply, "--accepted-sha256", sha256_file(reply), "--head", rhead,
          "--comment"] + R
    rc, body, out = t.stage(CP, env)
    t.check("post --comment without --post: no posting call", not t.gh_calls())
    rc, body, out = t.stage(CP + ["--post"], env)
    t.check("post --comment --post: one posting call", t.gh_calls() == ["POST comment"])
    t.expect("post --comment --post: read back by its id", body, "r18p", ("PASS",))
    t.check("post --comment --post: prints the id for close-round", "comment id 777" in body)
    if not t.real:
        # r3 in post: owed and future ids are read at the trial merge, and one the branch's commits delete is FOUND
        # (rr-text-forms-r1-triage-1); the control cites an id filed nowhere
        wref = t.g(W, "rev-parse", "--abbrev-ref", "HEAD")
        t.g(W, "checkout", "-q", "-b", "ids", rhead)
        t.write(W, "docs/prds/rr/owed/t1/67-gone.md", "# owed\n")
        t.g(W, "add", "-A")
        t.g(W, "commit", "-q", "-m", "docs: files one\n\n" + co)
        t.g(W, "rm", "-q", "docs/prds/rr/owed/t1/67-gone.md")
        t.g(W, "commit", "-q", "-m", "docs: retires one\n\n" + co)
        fhead = t.g(W, "rev-parse", "HEAD")
        t.write(t.remote, "docs/future/9988-filed-on-main.md", "# future\n")
        t.write(t.remote, "docs/prds/rr/owed/t1/88-filed-on-main.md", "# owed\n")
        t.g(t.remote, "add", "-A")
        t.g(t.remote, "commit", "-q", "-m", "main files two after the fork\n\n" + co)
        for what, cite, want in (("an owed and a future id filed on main after the fork, and an owed id the branch's "
                                  "commits delete, are FOUND", "owed t1/88, future/9988 and owed t1/67", "PASS"),
                                 ("control: an owed id filed nowhere is FAIL", "owed t1/89", "FAIL")):
            idsf = os.path.join(t.tmp, "ids-body.md")
            open(idsf, "w").write("It rests on %s.\n" % cite)
            rc, body, out = t.stage(["post", "--pr", "1", "--file", idsf, "--accepted-sha256", sha256_file(idsf),
                                     "--head", fhead] + R, dict(env, FAKE_HEAD=fhead))
            t.expect("post plant: r3: " + what, body, "r3", (want,))
        # --head given as a symbolic rev is read in this repository: inside the trial `HEAD` is the merge, whose
        # merge base would be the base tip, an object only the trial holds (rr-900-review1-triage-1)
        idsf = os.path.join(t.tmp, "ids-body.md")
        open(idsf, "w").write("It rests on owed t1/67.\n")
        rc, body, out = t.stage(["post", "--pr", "1", "--file", idsf, "--accepted-sha256", sha256_file(idsf),
                                 "--head", "HEAD"] + R, dict(env, FAKE_HEAD=fhead))
        t.expect("post plant: r3 --head HEAD: read at this repository's HEAD, the deleted id FOUND", body, "r3",
                 ("PASS",))
        t.check("post plant: --head HEAD: r18h and the header name the resolved head",
                ("named %s" % fhead) in body and ("head %s (named HEAD)" % fhead) in body, body[:400])
        # --base <sha> merges a commit, not a fetched base: an owed id filed on main after it reads NOT FOUND, so it
        # is JUDGE with the reason, never FAIL (rr-tf-delta2-triage-1)
        open(idsf, "w").write("It rests on owed t1/88.\n")
        rc, body, out = t.stage(["post", "--pr", "1", "--file", idsf, "--accepted-sha256", sha256_file(idsf),
                                 "--head", fhead, "--base", rhead] + R, dict(env, FAKE_HEAD=fhead))
        t.expect("post plant: r3 --base <sha>: an owed id filed on main after that commit is JUDGE", body, "r3",
                 ("JUDGE",))
        t.check("post plant: r3 --base <sha>: the JUDGE says why it is not a FAIL", "not a FAIL: --base " in body)
        t.g(t.remote, "reset", "-q", "--hard", rhead)
        t.g(W, "checkout", "-q", "-f", wref)
        t.g(W, "fetch", "-q", "origin")


def real_plants(t):
    """--self-test only: plants that need main's own content (the lint, a pinned test, a record)."""
    W, R = t.work, ["--repo", t.work, "--remote-url", t.remote]
    co = "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\n"
    t.g(W, "reset", "-q", "--hard", t.main)
    cm = os.path.join(W, "CLAUDE.md")
    placed = "### Credentials\n" in open(cm).read()
    open(cm, "w").write(open(cm).read().replace("### Credentials\n", "### Credentials\n- planted\n  a\n  b\n  c\n"
                                                                      "  d\n  e\n", 1))
    fn = "fn a_cached_conn_the_peer_closed_falls_through_although_heard"
    bd = (git(W, "grep", "-l", fn, "--", "crates")[1].decode().splitlines() or ["(absent)"])[0]
    src = open(os.path.join(W, bd)).read() if bd != "(absent)" else ""
    i = src.find(fn)
    j = src.find("{", i) + 1 if i >= 0 else -1
    if j > 0:
        open(os.path.join(W, bd), "w").write(src[:j] + "\n    let _planted = 1;" + src[j:])
    rec = os.path.join(W, "docs/prds/release-readiness/results/T13f.jsonl")
    rec_ok = os.path.isfile(rec)
    if rec_ok:
        os.remove(rec)
    census = os.path.join(t.tmp, "census.md")
    open(census, "w").write("## 3. Files\n\n| # | file |\n|---|---|\n| 1 | docs/named-tests.md |\n")
    t.write(W, "docs/named-tests.md", "Pins `a_named_case`, changed.\n")
    t.g(W, "config", "proxenos.checks.census", census)
    t.g(W, "add", "-A")
    t.g(W, "commit", "-q", "-m", "docs: planted lint, pin, record and census file\n\n" + co)
    rc, body, _ = t.stage(["range", "--branch", "feature"] + R)
    t.expect("real tree: a six-line CLAUDE.md checklist bullet fails the lint", body, "r8", ("FAIL",), placed,
             "CLAUDE.md on main has no '### Credentials' heading")
    t.expect("real tree: a pinned test edited with no Re-verified fails touched", body, "r9", ("FAIL",), j > 0,
             "T13d's pinned fn is not under crates/ on main")
    t.expect("real tree: a registered record's file removed fails validate", body, "r9v", ("FAIL",), rec_ok,
             "T13f.jsonl is not on main")
    t.expect("real tree: a census file changed is a FLAG", body, "r10", ("FAIL",))
    t.g(W, "config", "--unset", "proxenos.checks.census")


# ---------------------------------------------------------------- entry

def parser():
    ap = argparse.ArgumentParser(prog="scripts/checks.sh", description=__doc__.split("\n")[0])
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--test", action="store_true")
    common = argparse.ArgumentParser(add_help=False)
    for p in (ap, common):
        d = {} if p is ap else {"default": argparse.SUPPRESS}
        p.add_argument("--repo", **({"default": "."} if p is ap else d))
        p.add_argument("--out-dir", **d)
        p.add_argument("--remote-url", **d)
        p.add_argument("--base", **d)
        p.add_argument("--pr", **d)
        p.add_argument("--public", action="store_true", **d)
        p.add_argument("--keep", action="store_true", **d)
    sub = ap.add_subparsers(dest="stage")
    s = sub.add_parser("staged", parents=[common])
    s.add_argument("--msg", required=True)
    s.add_argument("--approved-msg-sha256")
    s.add_argument("--approved-diff-sha256")
    s.add_argument("--accepted-copy")
    s.add_argument("--lint", choices=["auto", "always", "never"], default="auto")
    s.add_argument("--local-base", action="store_true")
    c = sub.add_parser("commit", parents=[common])
    c.add_argument("--sha")
    c.add_argument("--approved-msg")
    c.add_argument("--approved-msg-sha256")
    c.add_argument("--approved-diff-sha256")
    c.add_argument("--approved-patch")
    c.add_argument("--file", nargs=2, action="append", metavar=("PATH", "SHA256"))
    c.add_argument("--prior-head")
    r = sub.add_parser("range", parents=[common])
    r.add_argument("--head")
    r.add_argument("--branch")
    r.add_argument("--batch", action="append")
    p = sub.add_parser("post", parents=[common])
    p.add_argument("--file", required=True)
    p.add_argument("--accepted-sha256", required=True)
    p.add_argument("--head", required=True)
    p.add_argument("--reply")
    p.add_argument("--comment", action="store_true")
    mx = p.add_mutually_exclusive_group()
    mx.add_argument("--fixed")
    mx.add_argument("--not-changed", action="store_true")
    p.add_argument("--accepted-copy")
    p.add_argument("--post", action="store_true")
    p.add_argument("--dry-run", action="store_true")
    return ap


def main():
    ap = parser()
    a = ap.parse_args()
    for k, v in (("out_dir", None), ("remote_url", None), ("base", None), ("pr", None), ("public", False),
                 ("keep", False)):
        if not hasattr(a, k):
            setattr(a, k, v)
    if a.test or a.self_test:
        return run_tests(a)
    if a.stage == "post":
        if a.post and a.dry_run:
            ap.error("post: --post and --dry-run together")
        if a.reply and a.comment:
            ap.error("post: --reply and --comment together")
        if a.reply and not (a.fixed or a.not_changed):
            ap.error("post --reply needs --fixed SHA or --not-changed")
        if not a.pr:
            ap.error("post needs --pr N")
    fn = {"staged": stage_staged, "commit": stage_commit, "range": stage_range, "post": stage_post}.get(a.stage)
    if not fn:
        ap.print_help()
        return 2
    os.environ.update(INNER)
    return fn(a)


if __name__ == "__main__":
    sys.exit(main())
