#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Name, at session start, background processes an earlier session left
# running in this repository. SessionStart hook, wired in .claude/settings.json.
#
# WHY THIS EXISTS.  A loop a session starts in the background outlives the
# session: its shell exits and the loop is re-parented to init, where no
# session ever looks.  On 2026-10-04 a Hermes-daily sampler (`bash ./sample.sh
# … 10`, an `ssh odin-dev` every 10 s) ran for 37 hours after its session
# closed and wrote 589,613 permanent audit rows, 47% of mac-dev's chain, which
# every later proxd start re-hashes (docs/future/0205, on gortyn/phase-6 until
# its close).  Nothing showed it.
# The next session is the first one that can ask the operator to stop it, so
# this tells that session.
#
# MATCH.  `ps -Awwo pid=,ppid=,etime=,args=`; a process is reported when
#   - its parent is init: pid 1, or a process whose name is launchd, systemd
#     or init (on Linux an orphan goes to the nearest subreaper, which on a
#     desktop seat is `systemd --user`), and
#   - its cwd (/proc on Linux, one batched `lsof -d cwd` elsewhere) is the
#     repository's main checkout or inside it, which covers every worktree
#     under .claude/worktrees, and
#   - its executable is not under a harness home (~/.claude, ~/.codex,
#     ~/.local/share/claude): the Codex app-server daemon keeps whatever cwd
#     it was started in and is the harness's own, not a session's loop.
# A daemon started from elsewhere (proxd, an app, a tray tool) has its own
# cwd and never matches.
#
# OUTPUT.  Nothing when nothing matches.  Otherwise one SessionStart
# additionalContext block (pid, elapsed, cwd, argv) plus a one-line
# systemMessage for the operator.  It reports; it never stops a process.
# FAIL OPEN: any error prints nothing and exits 0.
#
# Self-test (starts a real orphan in a temp repo):
#   python3 .claude/hooks/orphan-process-report.py --test
# Siblings: running-script-guard.py (its cwd lookup is the same).

import json
import os
import subprocess
import sys

INIT_NAMES = {"launchd", "systemd", "init"}
HARNESS_HOMES = (".claude", ".codex", os.path.join(".local", "share", "claude"))
PS_TIMEOUT = 5
ARGV_MAX = 300


def repo_root(start):
    """The main checkout of the repository `start` is in, or None."""
    try:
        r = subprocess.run(
            ["git", "-C", start, "rev-parse", "--path-format=absolute", "--git-common-dir"],
            capture_output=True, text=True, timeout=PS_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        return None
    if r.returncode != 0 or not r.stdout.strip():
        return None
    return os.path.realpath(os.path.dirname(r.stdout.strip()))


def parse_ps(ps_output):
    """[(pid, ppid, etime, args)] from `ps -Awwo pid=,ppid=,etime=,args=`."""
    rows = []
    for line in ps_output.splitlines():
        parts = line.split(None, 3)
        if len(parts) < 4 or not parts[0].isdigit() or not parts[1].isdigit():
            continue
        rows.append((int(parts[0]), int(parts[1]), parts[2], parts[3]))
    return rows


def orphans(rows):
    """Rows whose parent is pid 1 or a process named like init."""
    name = {}
    for pid, _ppid, _etime, args in rows:
        head = args.split(None, 1)[0] if args.split() else ""
        name[pid] = os.path.basename(head)
    return [r for r in rows if r[1] == 1 or name.get(r[1]) in INIT_NAMES]


def cwds(pids):
    """{pid: cwd} for the pids whose cwd can be read."""
    out = {}
    if not pids:
        return out
    if os.path.isdir("/proc/self"):
        for pid in pids:
            try:
                out[pid] = os.readlink("/proc/{}/cwd".format(pid))
            except OSError:
                pass
        return out
    try:
        r = subprocess.run(
            ["lsof", "-a", "-d", "cwd", "-Fpn", "-p", ",".join(str(p) for p in pids)],
            capture_output=True, text=True, timeout=PS_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        return out
    pid = None
    for line in r.stdout.splitlines():
        if line.startswith("p") and line[1:].isdigit():
            pid = int(line[1:])
        elif line.startswith("n") and pid is not None:
            out[pid] = line[1:]
    return out


def inside(path, root):
    path = os.path.realpath(path)
    return path == root or path.startswith(root + os.sep)


def harness_owned(args, home):
    head = args.split(None, 1)[0] if args.split() else ""
    if not os.path.isabs(head):
        return False
    head = os.path.realpath(head)
    return any(inside(head, os.path.realpath(os.path.join(home, h))) for h in HARNESS_HOMES)


def find(root, ps_output, cwd_of=cwds, home=None):
    """The orphaned processes running inside `root`: [(pid, etime, cwd, args)]."""
    home = home or os.path.expanduser("~")
    cands = [r for r in orphans(parse_ps(ps_output)) if not harness_owned(r[3], home)]
    where = cwd_of([r[0] for r in cands])
    hits = []
    for pid, _ppid, etime, args in cands:
        cwd = where.get(pid)
        if cwd and inside(cwd, root):
            hits.append((pid, etime, cwd, args))
    return hits


def render(root, hits):
    lines = [
        "Background processes are running in this repository ({}) with no parent "
        "session: an earlier session started them and they outlived it. Each may "
        "still be writing (a sampler left like this wrote 589,613 audit rows in 37 h, "
        "2026-10-04). Tell the operator what each "
        "one is; stop one only on the operator's word.".format(root),
    ]
    for pid, etime, cwd, args in hits:
        if len(args) > ARGV_MAX:
            args = args[:ARGV_MAX] + "…"
        lines.append("- pid {} (running {}), cwd {}: {}".format(pid, etime, cwd, args))
    return "\n".join(lines)


def main():
    try:
        try:
            data = json.load(sys.stdin)
        except ValueError:
            data = {}
        start = os.environ.get("CLAUDE_PROJECT_DIR") or data.get("cwd") or os.getcwd()
        root = repo_root(start)
        if not root:
            return 0
        ps = subprocess.run(["ps", "-Awwo", "pid=,ppid=,etime=,args="],
                            capture_output=True, text=True, timeout=PS_TIMEOUT)
        if ps.returncode != 0:
            return 0
        hits = find(root, ps.stdout)
    except Exception:
        return 0  # fail OPEN
    if hits:
        print(json.dumps({
            "systemMessage": "{} background process(es) from an earlier session are still "
                             "running in this repo (pid {}).".format(
                                 len(hits), ", ".join(str(h[0]) for h in hits)),
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": render(root, hits),
            },
        }))
    return 0


# ---------------------------------------------------------------------------
# Self-test.


def run_tests():
    import shutil
    import tempfile
    import time
    tmp = tempfile.mkdtemp(prefix="orphan-report-")
    failures = 0

    def report(name, ok, extra=""):
        nonlocal failures
        print("{} {}".format("PASS" if ok else "FAIL", name))
        if not ok:
            failures += 1
            if extra:
                print("     " + extra)

    try:
        root = os.path.realpath(os.path.join(tmp, "repo"))
        wt = os.path.join(root, ".claude", "worktrees", "w1")
        os.makedirs(wt)
        sibling = root + "-other"
        os.makedirs(sibling)
        home = os.path.join(tmp, "home")
        codex = os.path.join(home, ".codex", "bin", "codex")

        # Synthetic ps: pid 2 is systemd --user (a subreaper), 3 launchd.
        ps = "\n".join([
            "    2     1 10:00 /usr/lib/systemd/systemd --user",
            "    3     1 10:00 /sbin/launchd",
            "  101     1 01:00 bash ./sample.sh out.jsonl 10",
            "  102     2 01:00 ssh -N tunnel",
            "  103     3 01:00 python3 poll.py",
            "  104     1 01:00 bash ./elsewhere.sh",
            "  105     1 01:00 bash ./sibling.sh",
            "  106   999 01:00 bash ./has-a-parent.sh",
            "  107     1 01:00 bash ./no-cwd.sh",
            "  108     1 3-16:07:10 {} app-server daemon".format(codex),
            "  999     1 01:00 zsh",
            "garbage",
        ])
        where = {101: root, 102: wt, 103: os.path.join(wt, "sub"), 104: "/tmp",
                 105: sibling, 106: root, 108: wt, 999: "/"}
        hits = find(root, ps, cwd_of=lambda pids: {p: where[p] for p in pids if p in where},
                    home=home)
        got = sorted(h[0] for h in hits)
        report("orphan at the root, in a worktree, under init-named parents (reported)",
               got == [101, 102, 103], str(got))
        report("cwd outside the repo (silent)", 104 not in got)
        report("a sibling dir sharing the root's prefix (silent)", 105 not in got)
        report("a process with a live parent (silent)", 106 not in got)
        report("cwd unreadable (silent)", 107 not in got)
        report("a harness-home executable (silent)", 108 not in got)
        text = render(root, hits)
        report("render names pid, cwd and argv", "pid 101" in text and "sample.sh" in text, text)

        # A real orphan: a double fork from a shell in a real git repo.
        subprocess.run(["git", "init", "-q", root], check=True)
        r = repo_root(wt)
        report("repo_root from a subdirectory is the main checkout", r == root, str(r))
        subprocess.run(["bash", "-c", "cd {} && (exec -a orphan-report-probe sleep 30 &)".format(
            "'" + wt + "'")], check=True)
        time.sleep(0.5)
        live = subprocess.run(["ps", "-Awwo", "pid=,ppid=,etime=,args="],
                              capture_output=True, text=True, timeout=PS_TIMEOUT).stdout
        probe = [row for row in parse_ps(live) if row[3].startswith("orphan-report-probe")]
        try:
            if not probe:
                report("live orphan started", False, "no probe in ps")
            elif not orphans(parse_ps(live)) or probe[0] not in orphans(parse_ps(live)):
                ppid = probe[0][1]
                parent = [row[3] for row in parse_ps(live) if row[0] == ppid]
                print("SKIP live orphan detection: re-parented to pid {} ({}), not init".format(
                    ppid, parent[0] if parent else "?"))
            else:
                hits = find(root, live)
                report("live orphan in a worktree (reported)",
                       any(h[0] == probe[0][0] for h in hits), str(hits))
        finally:
            for row in probe:
                try:
                    os.kill(row[0], 9)
                except OSError:
                    pass
        report("not in a git repo (no root)", repo_root(sibling) is None)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("{} failure(s)".format(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main())
