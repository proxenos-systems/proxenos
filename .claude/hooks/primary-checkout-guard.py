#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Deny an edit of the PRIMARY checkout while it is on `main`.  PreToolUse hook
# on Edit|Write|MultiEdit|NotebookEdit, wired in .claude/settings.json.
#
# WHY THIS EXISTS.  2026-11-23: a `/code-review --fix` aimed at a builder's
# worktree ran in the primary checkout, on local main (it applied nothing that
# time).  Builders work in worktrees and the primary stays on main; a fixer, a
# skill or a subagent that resolves a path against the wrong checkout lands
# its edit on local main instead.  Measured 2026-11-26 (Claude Code 2.1.332):
# a PreToolUse hook sees a subagent's tool calls too, so this catches a
# skill's fixer as well as the session's own edits.
#
# WHAT IT REFUSES (operator ruling rr-tooling-plan-2): an edit whose target
# file's OWN checkout -- git run from the nearest existing directory of the
# file the edit would write, every symlink on its path resolved, so a link in a
# worktree that points into the primary is judged as the primary's file --
# is the primary (`--git-dir` equals `--git-common-dir`: a linked worktree,
# even one nested inside the primary's tree, has its own git dir), whose HEAD
# is the branch `main`, when the path is tracked or would be a new file git
# does not ignore -- and only in the repository this hook is installed in (the
# file's checkout shares this hook's own git common dir; ruling
# rr-tooling-guard-scope-1).  Everything else passes: any other repository's
# checkout, a symlink into one included (a session's memory folder is one);
# ignored files in the primary (the coordinator sessions' `.claude/` files);
# every linked worktree; the primary on any other branch or detached; a path
# outside any repo.
#
# THE ESCAPE is a person's: a command typed with `!` in the prompt runs
# outside the tool hooks, or the session is launched with
# PROXENOS_ALLOW_PRIMARY_EDIT=1 (read from this hook's own environment, which
# a Bash `export` inside the session does not reach).
#
# WHAT IT DOES NOT CATCH (documented, not fixtures): Bash writes into the
# primary (`sed -i`, `git apply`, `gh pr checkout`); a path whose `..` climbs
# out of a symlinked directory (it is normalized lexically before its links
# are resolved; what the edit tools do with such a path is not measured); an
# `env` entry in a settings file that sets the escape.  FAIL OPEN on
# unparseable input or any git error: a broken hook must never block a tool
# call.
#
# Self-test (throwaway repos and a linked worktree):
#   python3 .claude/hooks/primary-checkout-guard.py --test
# Siblings: git-destructive-guard.py · running-script-guard.py.

import json
import os
import subprocess
import sys
import time

EDIT_TOOLS = {"Edit", "Write", "MultiEdit", "NotebookEdit"}
ESCAPE = "PROXENOS_ALLOW_PRIMARY_EDIT"
# One budget for every git call a check makes, below settings.json's 10 s hook
# timeout: past it the harness cancels the hook and the edit goes through, so
# the guard fails open on its own path first.
GIT_BUDGET = 8.0
_deadline = None


def git_env():
    # A GIT_DIR or GIT_WORK_TREE inherited from the session would answer for
    # the wrong checkout.
    return {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}


def git(cwd, *args, git_bin="git"):
    left = GIT_BUDGET if _deadline is None else _deadline - time.monotonic()
    if left <= 0:
        raise subprocess.TimeoutExpired([git_bin, *args], 0)
    return subprocess.run([git_bin, "-C", cwd, *args], capture_output=True, text=True,
                          timeout=left, env=git_env())


def target_path(hook_input):
    tool_input = hook_input.get("tool_input") or {}
    path = tool_input.get("file_path") or tool_input.get("notebook_path") or ""
    if path and not os.path.isabs(path):
        path = os.path.join(hook_input.get("cwd") or os.getcwd(), path)
    return os.path.normpath(path) if path else ""


def own_common_dir(git_bin="git"):
    """The git common dir of the checkout this hook file sits in."""
    here = os.path.dirname(os.path.abspath(__file__))
    r = git(here, "rev-parse", "--path-format=absolute", "--git-common-dir", git_bin=git_bin)
    return os.path.realpath(r.stdout.strip()) if r.returncode == 0 and r.stdout.strip() else None


def check(hook_input, env=None, git_bin="git", home=None):
    """The refusal text, or None to let the edit through. `home` is the git
    common dir of the repository the guard protects (default: its own)."""
    global _deadline
    _deadline = time.monotonic() + GIT_BUDGET
    env = os.environ if env is None else env
    if hook_input.get("tool_name") not in EDIT_TOOLS:
        return None
    if env.get(ESCAPE) == "1":
        return None
    path = target_path(hook_input)
    if not path:
        return None
    start = os.path.dirname(os.path.realpath(path))
    while start and not os.path.isdir(start):
        parent = os.path.dirname(start)
        if parent == start:
            return None
        start = parent
    try:
        dirs = git(start, "rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir",
                   "--show-toplevel", git_bin=git_bin)
        if dirs.returncode != 0:
            return None
        git_dir, common_dir, top = dirs.stdout.splitlines()[:3]
        if os.path.realpath(git_dir) != os.path.realpath(common_dir):
            return None  # a linked worktree
        home = home or own_common_dir(git_bin)
        if home is None or os.path.realpath(common_dir) != home:
            return None  # another repository
        branch = git(top, "symbolic-ref", "-q", "--short", "HEAD", git_bin=git_bin)
        if branch.returncode != 0 or branch.stdout.strip() != "main":
            return None
        rel = os.path.relpath(os.path.realpath(path), os.path.realpath(top))
        if rel == ".." or rel.startswith(".." + os.sep):
            return None
        tracked = git(top, "ls-files", "--error-unmatch", "--", rel, git_bin=git_bin)
        if tracked.returncode not in (0, 1):
            return None  # a git error: fail open
        if tracked.returncode == 0:
            kind = "a tracked file"
        else:
            ignored = git(top, "check-ignore", "-q", "--", rel, git_bin=git_bin)
            if ignored.returncode == 0:
                return None
            if ignored.returncode != 1:
                return None  # a git error: fail open
            kind = "a new file git does not ignore"
    except (OSError, subprocess.SubprocessError, ValueError):
        return None
    real = os.path.realpath(path)
    shown = path if real == path else "{} (resolves to {})".format(path, real)
    return ("PRIMARY CHECKOUT ON MAIN: {path} is {kind} of the primary checkout ({top}), whose "
            "HEAD is `main`. An edit here lands on local main, not in the worktree the work "
            "belongs to. Make the change in that worktree (or a new one: `git worktree add`). "
            "If the edit is meant for the primary on main, a person makes it: a command typed "
            "with `!` in the prompt runs outside this hook, or the session is launched with "
            "{escape}=1.").format(path=shown, kind=kind, top=top, escape=ESCAPE)


def main():
    try:
        reason = check(json.load(sys.stdin))
    except Exception:
        return 0  # fail OPEN
    if reason:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }}))
    return 0


# ---------------------------------------------------------------------------
# Self-test.


def run_tests():
    import shutil
    import tempfile
    root = os.path.realpath(tempfile.mkdtemp(prefix="primary-guard-"))
    failures = 0

    def report(name, ok, extra=""):
        nonlocal failures
        print("{} {}".format("PASS" if ok else "FAIL", name))
        if not ok:
            failures += 1
            if extra:
                print("     " + extra)

    def g(cwd, *args):
        r = subprocess.run(["git", "-C", cwd, "-c", "user.name=t", "-c", "user.email=t@t",
                            "-c", "commit.gpgsign=false", *args], capture_output=True, text=True,
                           env=git_env())
        if r.returncode != 0:
            raise RuntimeError("git {}: {}".format(" ".join(args), r.stderr))
        return r.stdout

    def edit(path, tool="Edit", cwd=None):
        key = "notebook_path" if tool == "NotebookEdit" else "file_path"
        return {"tool_name": tool, "tool_input": {key: path}, "cwd": cwd or root}

    none = {}
    try:
        primary = os.path.join(root, "primary")
        os.makedirs(os.path.join(primary, "src"))
        with open(os.path.join(primary, ".gitignore"), "w") as f:
            f.write(".claude/*\n")
        with open(os.path.join(primary, "src", "lib.rs"), "w") as f:
            f.write("fn main() {}\n")
        g(root, "init", "-q", "-b", "main", primary)
        g(primary, "add", "-A")
        g(primary, "commit", "-qm", "base")
        os.makedirs(os.path.join(primary, ".claude"))
        tracked = os.path.join(primary, "src", "lib.rs")
        worktree = os.path.join(root, "wt")
        g(primary, "worktree", "add", "-q", "-b", "work", worktree)
        nested = os.path.join(primary, ".claude", "worktrees", "x")
        g(primary, "worktree", "add", "-q", "-b", "nested", nested)

        home = os.path.realpath(os.path.join(primary, ".git"))

        def guard(hook_input, env, git_bin="git"):  # the fixture's primary is home
            return check(hook_input, env, git_bin, home)

        r = guard(edit(tracked), none)
        report("primary on main, Edit of a tracked file (deny)",
               r is not None and "a tracked file" in r and "PROXENOS_ALLOW_PRIMARY_EDIT=1" in r, r or "")
        report("primary on main, MultiEdit (deny)", guard(edit(tracked, "MultiEdit"), none) is not None)
        report("primary on main, NotebookEdit (deny)",
               guard(edit(os.path.join(primary, "src", "n.ipynb"), "NotebookEdit"), none) is not None)
        r = guard(edit(os.path.join(primary, "src", "new", "deep", "new.rs"), "Write"), none)
        report("primary on main, Write of a new file in a new dir, not ignored (deny)",
               r is not None and "a new file git does not ignore" in r, r or "")
        report("primary on main, a relative path against the primary as cwd (deny)",
               guard(edit("src/lib.rs", cwd=primary), none) is not None)
        r = guard(edit(os.path.join(primary, ".claude", "rr-questions.md"), "Write"), none)
        report("primary on main, Write of an ignored file (allow)", r is None, r or "")
        r = guard(edit(os.path.join(worktree, "src", "lib.rs")), none)
        report("a linked worktree, tracked file (allow)", r is None, r or "")
        r = guard(edit(os.path.join(nested, "src", "lib.rs")), none)
        report("a worktree nested inside the primary's tree, tracked file (allow)", r is None, r or "")
        r = guard(edit(tracked), {"PROXENOS_ALLOW_PRIMARY_EDIT": "1"})
        report("primary on main, the escape set to 1 (allow)", r is None, r or "")
        report("primary on main, the escape set to another value (deny)",
               guard(edit(tracked), {"PROXENOS_ALLOW_PRIMARY_EDIT": "yes"}) is not None)
        report("primary on main, git missing (allow: fail open)",
               guard(edit(tracked), none, git_bin=os.path.join(root, "no-git")) is None)
        other = os.path.join(root, "other")
        os.makedirs(os.path.join(other, "notes"))
        with open(os.path.join(other, "notes", "m.md"), "w") as f:
            f.write("x\n")
        g(root, "init", "-q", "-b", "main", other)
        g(other, "add", "-A")
        g(other, "commit", "-qm", "base")
        r = guard(edit(os.path.join(other, "notes", "m.md")), none)
        report("another repository's primary on main, tracked file (allow)", r is None, r or "")
        link = os.path.join(root, "memory-link")
        os.symlink(os.path.join(other, "notes"), link)
        r = guard(edit(os.path.join(link, "new.md"), "Write"), none)
        report("another repository's primary on main through a symlink, new file (allow)", r is None, r or "")
        r = check(edit(tracked), none)
        report("this hook's own repository is home by default: the fixture is not it (allow)", r is None, r or "")
        outside = os.path.join(root, "loose", "a.txt")
        os.makedirs(os.path.dirname(outside))
        report("a path outside any repo (allow)", guard(edit(outside), none) is None)
        report("a Bash call (allow: out of scope)",
               guard({"tool_name": "Bash", "tool_input": {"command": "sed -i x " + tracked}}, none) is None)
        report("no tool_name (allow)", guard({"tool_input": {"file_path": tracked}}, none) is None)
        report("no path (allow)", guard({"tool_name": "Edit", "tool_input": {}}, none) is None)
        dotted = os.path.join(primary, "..notes.md")
        with open(dotted, "w") as f:
            f.write("x\n")
        r = guard(edit(dotted, "Write"), none)
        report("primary on main, a new top-level file named `..notes.md` (deny)",
               r is not None and "a new file git does not ignore" in r, r or "")
        os.remove(dotted)
        slow = os.path.join(root, "slow-git")
        with open(slow, "w") as f:
            # One process, so the timeout's kill ends it and no child holds the pipe.
            f.write("#!/usr/bin/env python3\nimport os, sys, time\ntime.sleep(0.4)\n"
                    "os.execvp('git', ['git'] + sys.argv[1:])\n")
        os.chmod(slow, 0o755)
        global GIT_BUDGET
        saved_budget, GIT_BUDGET = GIT_BUDGET, 1.0
        try:
            began = time.monotonic()
            r = guard(edit(tracked), none, git_bin=slow)
            took = time.monotonic() - began
        finally:
            GIT_BUDGET = saved_budget
        # It must reach the budget: a git that cannot run fails open at once.
        report("primary on main, a slow git past the whole check's budget (allow: fail open, in budget)",
               r is None and 0.8 <= took < 1.5, "took {:.2f} s, {}".format(took, r))
        lsfail = os.path.join(root, "ls-files-fails-git")
        with open(lsfail, "w") as f:
            # ls-files errors (exit 128) while every other git call is real, so a
            # new file then reaches check-ignore, which says "not ignored" (1).
            f.write("#!/usr/bin/env python3\nimport os, sys\n"
                    "if 'ls-files' in sys.argv[1:]:\n    sys.exit(128)\n"
                    "os.execvp('git', ['git'] + sys.argv[1:])\n")
        os.chmod(lsfail, 0o755)
        r = guard(edit(os.path.join(primary, "src", "fresh.rs"), "Write"), none, git_bin=lsfail)
        report("primary on main, git ls-files itself errors (allow: fail open)", r is None, r or "")
        wt_link = os.path.join(worktree, "src", "into-primary.rs")
        os.symlink(tracked, wt_link)
        r = guard(edit(wt_link), none)
        report("primary on main, Edit through a worktree symlink to a tracked primary file (deny)",
               r is not None and "a tracked file" in r and "resolves to " + tracked in r, r or "")
        os.remove(wt_link)

        g(primary, "switch", "-q", "-c", "side")
        r = guard(edit(tracked), none)
        report("primary on another branch, tracked file (allow)", r is None, r or "")
        g(primary, "switch", "-q", "--detach", "main")
        r = guard(edit(tracked), none)
        report("primary detached at main, tracked file (allow)", r is None, r or "")
        g(primary, "switch", "-q", "main")
        report("primary back on main, tracked file (deny)", guard(edit(tracked), none) is not None)

        env = dict(os.environ, GIT_DIR=os.path.join(worktree, ".git"))
        saved = os.environ.copy()
        os.environ.clear()
        os.environ.update(env)
        try:
            report("an inherited GIT_DIR does not answer for the file's checkout (deny)",
                   guard(edit(tracked), none) is not None)
        finally:
            os.environ.clear()
            os.environ.update(saved)

        if failures == 0:
            envelope = json.loads(json.dumps({"hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "deny",
                "permissionDecisionReason": "x"}}))
            report("deny envelope is valid hook JSON",
                   envelope["hookSpecificOutput"]["permissionDecision"] == "deny")
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("{} failure(s)".format(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main())
