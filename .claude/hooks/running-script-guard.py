#!/usr/bin/env python3
# Deny an Edit/Write of a shell script that a shell is executing RIGHT NOW.
# PreToolUse hook on Edit|Write, wired in .claude/settings.json.
#
# WHY THIS EXISTS.  bash/sh/zsh do not slurp a script: they read and parse it
# incrementally by byte offset.  An insert or delete ahead of the read cursor
# shifts every later byte, the interpreter resumes mid-token and dies with a
# syntax error that quotes a FRAGMENT of a line which is valid on disk --
# `bash -n` passes afterwards, the line number lies, and it reads like a bug
# in the script.  Observed 2026-08-19: a background merge driver was mid-run
# when its helper gained a guard, and it halted on `eadRefOid --jq .headRefOid)`.
# The rule ("write a NEW file and re-invoke, or wait") lived as recall; this
# makes it structural at the one moment it matters.
#
# SCOPE.  Only shells are offset-readers.  Python compiles the whole module,
# node/bun read the whole file before running it, so those heads are NOT
# matched (the plan sketch listed node|bun; the hazard's own mechanism rules
# them out).  Candidate files: `.sh` / `.bash` / `.zsh` / `.ksh`, or an
# extensionless file whose first line is a `#!` naming a shell (hooks such as
# .githooks/pre-push).  Anything else returns before spawning `ps`.
#
# MATCH.  `ps -Awwo pid=,args=`; a process whose argv head (basename) is a
# shell and whose argv contains the edited file's absolute path is a hit.  A
# RELATIVE argv path (`bash ./scripts/gate.sh`) is resolved against that
# process's cwd (/proc on Linux, `lsof -d cwd` elsewhere); when the cwd cannot
# be read, a tail match is enough to deny -- the reason carries pid + argv so
# the operator can judge a same-named script in another checkout.
#
# FAIL OPEN on anything unparseable or a failing `ps`.  There is no `!`
# escape for an Edit: the sanctioned moves ARE the alternatives -- wait for the
# run to finish, or write the change to a new file and re-invoke.
#
# Self-test (starts a real `bash` on a temp script):
#   python3 .claude/hooks/running-script-guard.py --test
# Siblings: git-destructive-guard.py (deny) · prose-grep-warn.py (warn) ·
# shellsplit.py (their shared segment split).

import json
import os
import platform
import re
import shlex
import subprocess
import sys

SHELL_HEADS = {"sh", "bash", "zsh", "dash", "ksh", "mksh"}
SHELL_EXTS = (".sh", ".bash", ".zsh", ".ksh")
PS_TIMEOUT = 5


def is_shell_script(path):
    base = os.path.basename(path)
    if base.lower().endswith(SHELL_EXTS):
        return True
    if "." in base:
        return False
    try:
        with open(path, "rb") as f:
            first = f.readline(200)
    except OSError:
        return False
    return first.startswith(b"#!") and any(
        h in first.decode("ascii", "replace") for h in ("sh", "bash", "zsh"))


def process_cwd(pid):
    proc = "/proc/{}/cwd".format(pid)
    try:
        return os.readlink(proc)
    except OSError:
        pass
    if platform.system() == "Linux":
        return None
    try:
        r = subprocess.run(["lsof", "-a", "-p", str(pid), "-d", "cwd", "-Fn"],
                           capture_output=True, text=True, timeout=PS_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        return None
    for line in r.stdout.splitlines():
        if line.startswith("n"):
            return line[1:]
    return None


def running_shells(ps_output):
    """[(pid, argv)] for every ps line whose head is a shell."""
    hits = []
    for line in ps_output.splitlines():
        m = re.match(r"\s*(\d+)\s+(.*)$", line)
        if not m:
            continue
        pid, args = int(m.group(1)), m.group(2)
        try:
            argv = shlex.split(args)
        except ValueError:
            argv = args.split()
        if not argv:
            continue
        if os.path.basename(argv[0]) in SHELL_HEADS:
            hits.append((pid, argv))
    return hits


def match(target, hits, cwd_of=process_cwd):
    """Return (pid, argv) of a shell running `target`, or None."""
    target = os.path.realpath(target)
    for pid, argv in hits:
        for word in argv[1:]:
            if word.startswith("-"):
                continue
            if os.path.isabs(word):
                if os.path.realpath(word) == target:
                    return pid, argv
                continue
            if not target.endswith(os.sep + word.lstrip("./")):
                continue
            cwd = cwd_of(pid)
            if cwd is None or os.path.realpath(os.path.join(cwd, word)) == target:
                return pid, argv
    return None


def check(hook_input, ps_output=None, cwd_of=process_cwd):
    if hook_input.get("tool_name") not in {"Edit", "Write", "MultiEdit"}:
        return None
    path = (hook_input.get("tool_input") or {}).get("file_path") or ""
    if not path:
        return None
    if not os.path.isabs(path):
        path = os.path.join(hook_input.get("cwd") or os.getcwd(), path)
    if not os.path.isfile(path) or not is_shell_script(path):
        return None
    if ps_output is None:
        try:
            r = subprocess.run(["ps", "-Awwo", "pid=,args="], capture_output=True,
                               text=True, timeout=PS_TIMEOUT)
        except (OSError, subprocess.SubprocessError):
            return None
        if r.returncode != 0:
            return None
        ps_output = r.stdout
    hit = match(path, running_shells(ps_output), cwd_of)
    if hit is None:
        return None
    pid, argv = hit
    return ("RUNNING SCRIPT: {path} is being executed right now by pid {pid} "
            "(`{argv}`). A shell reads its script incrementally by byte offset, "
            "so editing it in place corrupts the run mid-token. Wait for the run "
            "to finish, or write the change to a NEW file and re-invoke that. "
            "If this is a same-named script from another checkout, the argv "
            "above says so.").format(path=path, pid=pid, argv=" ".join(argv))


def main():
    try:
        data = json.load(sys.stdin)
        reason = check(data)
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


def _edit(path, tool="Edit"):
    return {"tool_name": tool, "tool_input": {"file_path": path}}


def run_tests():
    import shutil
    import tempfile
    import time
    root = tempfile.mkdtemp(prefix="running-guard-")
    failures = 0

    def report(name, ok, extra=""):
        nonlocal failures
        print("{} {}".format("PASS" if ok else "FAIL", name))
        if not ok:
            failures += 1
            if extra:
                print("     " + extra)

    try:
        script = os.path.join(root, "long.sh")
        with open(script, "w") as f:
            f.write("#!/usr/bin/env bash\nsleep 30\n")
        hook = os.path.join(root, "pre-push")
        with open(hook, "w") as f:
            f.write("#!/usr/bin/env bash\nsleep 30\n")
        rust = os.path.join(root, "lib.rs")
        with open(rust, "w") as f:
            f.write("fn main() {}\n")
        py = os.path.join(root, "tool.py")
        with open(py, "w") as f:
            f.write("import time; time.sleep(30)\n")
        other = os.path.join(root, "other", "long.sh")
        os.makedirs(os.path.dirname(other))
        shutil.copy(script, other)

        # Live processes: absolute path, relative path, an extensionless hook,
        # python (excluded head).
        procs = [
            subprocess.Popen(["bash", script], stdout=subprocess.DEVNULL),
            subprocess.Popen(["bash", "./long.sh"], cwd=root, stdout=subprocess.DEVNULL),
            subprocess.Popen(["bash", hook], stdout=subprocess.DEVNULL),
            subprocess.Popen([sys.executable, py], stdout=subprocess.DEVNULL),
        ]
        time.sleep(0.3)
        try:
            r = check(_edit(script))
            report("Edit of a running .sh, absolute argv (deny)", r is not None and "pid" in (r or ""), r or "")
            report("Write of a running .sh (deny)", check(_edit(script, "Write")) is not None)
            report("Edit of a running extensionless shebang hook (deny)", check(_edit(hook)) is not None)
            r = check(_edit(other))
            report("same basename in another dir, cwd resolvable (silent)", r is None, r or "")
            report("Edit of a running .py (silent: python compiles whole module)", check(_edit(py)) is None)
            report("Edit of a .rs (silent, no ps)", check(_edit(rust)) is None)
        finally:
            for p in procs:
                p.kill()
                p.wait()
        time.sleep(0.2)
        report("Edit of the same .sh after the run ended (silent)", check(_edit(script)) is None)

        # Synthetic ps output: relative argv whose cwd cannot be read -> deny
        # on the tail match; relative argv whose cwd resolves elsewhere -> silent;
        # a node head -> silent; flags before the path are skipped.
        fake = "  111 bash -x ./long.sh\n  222 node long.sh\n  333 /bin/zsh {}\n".format(script)
        r = check(_edit(script), ps_output=fake, cwd_of=lambda pid: None)
        report("relative argv, cwd unreadable (deny on tail match)", r is not None and "111" in (r or ""), r or "")
        r = check(_edit(script), ps_output="  111 bash ./long.sh\n",
                  cwd_of=lambda pid: os.path.join(root, "other"))
        report("relative argv resolving to another dir (silent)", r is None, r or "")
        r = check(_edit(script), ps_output="  222 node {}\n".format(script))
        report("node head (silent)", r is None, r or "")
        r = check(_edit(script), ps_output="  333 /bin/zsh -e {}\n".format(script))
        report("zsh with a flag before the path (deny)", r is not None, r or "")
        r = check(_edit(script), ps_output="garbage line\n\x00\n")
        report("garbage ps output (silent)", r is None)
        report("missing tool_name (silent)", check({"tool_input": {"file_path": script}}) is None)
        report("Bash tool (silent)", check({"tool_name": "Bash", "tool_input": {"command": "x"}}) is None)
        report("nonexistent file (silent)", check(_edit(os.path.join(root, "new.sh"))) is None)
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
