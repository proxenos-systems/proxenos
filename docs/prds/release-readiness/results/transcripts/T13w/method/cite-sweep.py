# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# T13w: every line cite into docs/prds/release-readiness/README.md, with where its target is now.
#   python3 -I cite-sweep.py <repo> <base sha> <the sha before the shift>
# For each `README.md:N[-M]` cite (the full path anywhere; the bare name only in a file under
# docs/prds/release-readiness/), the commit that first wrote the cite is found (`git log -S`), the
# cited lines are read at that commit, and the same lines are looked for at <base>:
#   not-moved      the same lines at the same numbers
#   moved-to A-B   the same lines found once, at A-B
#   ambiguous      found more than once
#   text-changed   not found as written
# A moved cite also says whether its lines still sat at the cited numbers at <the sha before the
# shift> (moved by the shift) or not (moved earlier). A bare `README.md:N` outside that tree is
# listed as other-readme. Read-only: git show, git log, git grep.
import re, subprocess, sys

repo, base, before = sys.argv[1:4]
RR = "docs/prds/release-readiness/README.md"
def git(*a): return subprocess.run(["git", "-C", repo, *a], capture_output=True, text=True).stdout
cache = {}
def rr(c):
    if c not in cache: cache[c] = git("show", f"{c}:{RR}").split("\n")
    return cache[c]
pat = re.compile(r"(?<![\w/.-])((?:docs/prds/release-readiness/)?README\.md):(\d+)(?:-(\d+))?")
for h in filter(None, git("grep", "-n", "-E", r"README\.md:[0-9]+", base, "--").split("\n")):
    _, f, ln, text = h.split(":", 3)
    for m in pat.finditer(text):
        if m.group(1) == "README.md" and not f.startswith("docs/prds/release-readiness/"):
            print(f"other-readme\t{f}:{ln}\t{m.group(0)}"); continue
        a = int(m.group(2)); b = int(m.group(3) or a)
        intro = git("log", "--reverse", "--format=%H", "-S", m.group(0), base, "--", f).split()
        old = rr(intro[0])[a-1:b]
        now = rr(base)
        if now[a-1:b] == old: cls = "not-moved"
        else:
            loc = [i for i in range(len(now)) if now[i:i+len(old)] == old]
            if len(loc) == 1:
                cls = f"moved-to {loc[0]+1}-{loc[0]+len(old)}\t" + ("moved-by-the-shift" if rr(before)[a-1:b] == old else "moved-earlier")
            else: cls = "ambiguous" if loc else "text-changed"
        print(f"{cls}\t{f}:{ln}\t{m.group(0)}\twritten {intro[0][:9]}")
