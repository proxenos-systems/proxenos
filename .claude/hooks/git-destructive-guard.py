#!/usr/bin/env python3
# Deny -- at the point of action -- a git command that would discard work that
# is not committed anywhere.  PreToolUse hook on Bash, wired in
# .claude/settings.json (repo scope) and, with --global, in a seat's
# ~/.claude/settings.json (user scope) so non-proxenos repos get it too.
#
# WHY THIS EXISTS.  2026-08-15: `git reset --hard HEAD~1` in a dirty tree
# destroyed four files of uncommitted work; nothing recovered them.  The rule
# that followed ("run `git status --short` first; if it prints anything, stop")
# lived as a memory the model had to recall and then choose to obey, and the
# recall check found a session that performed every check and then offered to
# skip the backup.  This hook makes the rule structural: the destructive shape
# is refused BEFORE it runs, the refusal shows exactly what would be lost, and
# the human -- not the model -- decides by typing `! git ...` in the prompt
# (the `!` prefix runs the line in the session without going through the tool
# call, so no hook sees it).  That is the ONE sanctioned escape.
#
# WHAT IT CATCHES (per segment, after a quote-aware split and heredoc/comment
# stripping; cwd tracked across `cd` segments and `git -C`):
#   whole-tree  reset --hard|--merge · checkout -f · stash drop|clear
#               -> deny when tracked changes exist in the resolved cwd
#                  (stash: when the stash has entries -- those are the loss)
#   clean       clean with -f/--force and no -n/--dry-run/-i, optionally scoped
#               `-- <paths>`  -> deny when untracked (with -x: ignored) files
#               exist under the paths; the reason lists only those files
#   path-scoped checkout [<tree-ish>] -- <paths> · checkout <path> (a path that
#               is not a ref) · restore <paths> (not --staged-only)
#               -> deny when tracked changes exist UNDER THOSE PATHS (kickoff
#               D3): this is the splice-restore habit the recall memory forbids
#               (55 of 84 historical path-scoped calls); the reason names the
#               post-hoc recovery and the pre-emptive pattern
#   branch -D   branch -D|--delete --force <b>  -> deny when <b> is an ancestor
#               of neither HEAD nor main/origin/main (the exact case `-d`
#               refuses); tree state irrelevant.  A SQUASH-merged branch is
#               never an ancestor, so this false-denies after every squash
#               merge: that is why `allow_squash_merge=false` is set on every
#               repo this hook guards (kickoff D5), and the reason says
#               "`git fetch` first" for the merged-but-not-yet-pulled case.
#
# WHAT IT DOES NOT CATCH (documented, not fixtures).  This is a tripwire
# against a habit, not a control against an adversarial composer: `sh -c
# "git reset --hard"`, `rm -rf .git`, a splice loop written as a heredoc
# script and then executed (`bash /tmp/splice.sh` -- the hook sees `bash`,
# not the `git checkout -q -- "$F"` inside; 2 of 4 historical `-q` hits),
# `git -c` tricks, `--work-tree=` (skipped, fail-open).  `! git ...`, `if git
# ...`, `exec git ...` ARE caught (wrapper tokens) -- see WRAPPERS.  A path argument that
# is an unexpanded variable (`"$F"`) falls back to the whole-tree check, so
# the in-line `for F in ...; do git checkout -- "$F"; done` loop IS caught.
#
# FAIL OPEN.  Anything unparseable, any git subprocess failure, a cwd that is
# not a repo -> exit 0, no output.  A wrong deny is worse than today (today is
# no guard at all); a missed deny is today's baseline.  The porcelain check is
# the ground truth, so the parser only has to be right about WHICH check to
# run, not about whether the tree is dirty.
#
# --global: user-scope invocation.  Exit 0 without looking when the project
# ships its own copy of this file (`$CLAUDE_PROJECT_DIR/.claude/hooks/
# git-destructive-guard.py` exists), so a repo that carries the hook fires it
# exactly once even when both scopes match.  The user-scope settings line is
# the same shell probe as the repo one with an absolute path into a checkout
# of this repo plus `--global`.
#
# Self-test (builds throwaway repos under a tempdir; needs `git`):
#   python3 .claude/hooks/git-destructive-guard.py --test
# Siblings: shellsplit.py (shared segment split) · prose-grep-warn.py (warn) ·
# running-script-guard.py (deny on Edit|Write of a running shell script).

import json
import os
import re
import shlex
import subprocess
import sys

from shellsplit import split_segments

HOOK_BASENAME = "git-destructive-guard.py"
# `!` is here because of a measured bypass: the first live probe on a
# non-proxenos repo saw the model answer a deny by re-issuing the SAME command
# as `! git clean -f -- <file>` THROUGH the Bash tool -- bash's `!` only
# negates the exit status, so the file was gone.  The `!` escape is the
# operator's prompt-line prefix, never a token inside a tool call.
WRAPPERS = {"sudo", "time", "env", "command", "nice", "nohup", "caffeinate",
            "exec", "do", "then", "else", "{", "!", "if", "while", "until"}
# git global options that take a value as the NEXT token.
GIT_VALUE_OPTS = {"-C", "-c", "--exec-path", "--git-dir", "--work-tree",
                  "--namespace", "--super-prefix", "--config-env"}
# Presence of any of these means the segment's tree is not the cwd's: skip it.
GIT_TREE_OVERRIDES = ("--git-dir", "--work-tree", "--bare")
PORCELAIN_CAP = 20
GIT_TIMEOUT = 5

ESCAPE = ("If the loss is intended, the HUMAN runs it: the operator types "
          "`! git ...` at the Claude Code prompt, which executes outside the "
          "tool call. A `!` inside a Bash tool command is NOT that -- it only "
          "negates the exit status and this guard treats it as the same "
          "command. Do not retry with a prefix; report the refusal.")
WHOLE_TREE_ALTERNATIVES = (
    "Sanctioned alternatives: `git stash push -u` (then confirm with "
    "`git stash list`), a commit on a branch, or a worktree for the "
    "experiment.")
PATH_ALTERNATIVES = (
    "This session made the changes under that path, so it can reverse them "
    "itself: `git diff -- <path>` shows what is there. Pre-emptive pattern for "
    "a splice: read the file into a variable BEFORE editing and restore it in "
    "`finally`, instead of a post-hoc `checkout --`.")
STASH_ALTERNATIVES = (
    "A stash is the only copy of what it holds. `git stash show -p <entry>` "
    "to inspect; `git stash pop`/`apply` to bring it back first; `git stash "
    "branch <name>` to keep it as a commit.")
BRANCH_ALTERNATIVES = (
    "`git branch -d` refuses exactly this case. If the branch WAS merged "
    "remotely, `git fetch` first so origin/main knows; otherwise `git tag "
    "keep/<branch> <branch>` or `git merge --no-ff` before deleting.")


# --------------------------------------------------------------------------
# Parsing


def strip_heredocs(command):
    """Remove heredoc bodies so a `cat > doc.md <<'EOF' ... git reset --hard
    ... EOF` writes prose about the command without tripping the guard.
    Line-based: an operator line queues its delimiters; body lines up to the
    matching terminator are dropped."""
    out = []
    pending = []  # (delimiter, strip_leading_tabs)
    for line in command.split("\n"):
        if pending:
            delim, dash = pending[0]
            probe = line.lstrip("\t") if dash else line
            if probe == delim:
                pending.pop(0)
            continue
        for m in re.finditer(r"<<(-?)\s*(?:'([^']+)'|\"([^\"]+)\"|\\?(\S+))", line):
            delim = m.group(2) or m.group(3) or m.group(4)
            pending.append((delim, m.group(1) == "-"))
        out.append(line)
    return "\n".join(out)


def git_head(tokens):
    """Strip env assignments and wrappers; return the argv after `git` or None."""
    i = 0
    while i < len(tokens):
        t = tokens[i]
        if re.match(r"[A-Za-z_][A-Za-z0-9_]*=", t) or t in WRAPPERS:
            i += 1
            continue
        if t == "timeout":
            i += 1
            while i < len(tokens) and (tokens[i].startswith("-")
                                       or re.fullmatch(r"\d+[smhd]?", tokens[i])):
                i += 1
            continue
        break
    if i >= len(tokens):
        return None
    if tokens[i].rsplit("/", 1)[-1] != "git":
        return None
    return tokens[i + 1:]


def split_git_globals(args, cwd):
    """Consume git's global options. Returns (cwd, subcommand, subargs) or
    None when the tree is overridden (fail open) or no subcommand follows."""
    i = 0
    while i < len(args):
        t = args[i]
        if not t.startswith("-"):
            return cwd, t, args[i + 1:]
        if t.startswith(GIT_TREE_OVERRIDES):
            return None
        if t.startswith("-C") and len(t) > 2:
            cwd = os.path.join(cwd, t[2:])
            i += 1
        elif t in GIT_VALUE_OPTS:
            if i + 1 >= len(args):
                return None
            if t == "-C":
                cwd = os.path.join(cwd, args[i + 1])
            i += 2
        else:
            i += 1  # --no-pager, -p, --literal-pathspecs, --foo=bar, ...
    return None


def short_flags(args):
    """Letters from every bundled short option (-fdx -> f d x)."""
    letters = set()
    for a in args:
        if re.fullmatch(r"-[A-Za-z]+", a):
            letters.update(a[1:])
    return letters


def positional(args, value_flags=()):
    """Positional args and whether a `--` separator was present."""
    pos, seen_ddash = [], False
    i = 0
    while i < len(args):
        a = args[i]
        if not seen_ddash and a == "--":
            seen_ddash = True
        elif seen_ddash or not a.startswith("-") or a == "-":
            pos.append(a)
        elif a in value_flags:
            i += 1
        i += 1
    return pos, seen_ddash


def classify(sub, args):
    """Map a git subcommand to a (kind, detail) check, or None."""
    flags = short_flags(args)
    longs = {a.split("=", 1)[0] for a in args if a.startswith("--")}
    if sub == "reset":
        if "--hard" in longs or "--merge" in longs:
            return ("tracked", [])
        return None
    if sub == "clean":
        if "n" in flags or "i" in flags or "--dry-run" in longs or "--interactive" in longs:
            return None
        if "f" not in flags and "--force" not in longs:
            return None  # git itself refuses without -f (clean.requireForce)
        paths, _ = positional(args, value_flags={"-e", "--exclude"})
        ignored = "x" in flags or "X" in flags
        return ("untracked", {"paths": paths, "ignored": ignored})
    if sub == "checkout":
        if "p" in flags or "--patch" in longs:
            return None
        if "f" in flags or "--force" in longs:
            return ("tracked", [])
        if flags & {"b", "B", "t"} or longs & {"--orphan", "--track", "--detach"}:
            return None
        pos, ddash = positional(args)
        if ddash:
            # `checkout [<tree-ish>] -- <paths>`: the tree-ish sits before `--`.
            before = []
            for a in args:
                if a == "--":
                    break
                if not a.startswith("-"):
                    before.append(a)
            paths = pos[len(before):]
            return ("tracked", paths) if paths else None
        if not pos:
            return None
        return ("checkout-ambiguous", pos)
    if sub == "restore":
        staged = "S" in flags or "--staged" in longs
        worktree = "W" in flags or "--worktree" in longs
        if staged and not worktree:
            return None  # index only; the worktree copy survives
        if "p" in flags or "--patch" in longs:
            return None
        paths, _ = positional(args, value_flags={"-s", "--source"})
        if not paths:
            return None  # git refuses: "you must specify path(s) to restore"
        return ("tracked", paths)
    if sub == "stash":
        pos, _ = positional(args)
        if pos and pos[0] in {"drop", "clear"}:
            return ("stash", pos[1:2])
        return None
    if sub == "branch":
        force = "D" in flags or ("d" in flags and "f" in flags) or (
            "--delete" in longs and ("--force" in longs or "f" in flags)) or (
            "D" in flags)
        if not force:
            return None
        names, _ = positional(args)
        # `branch -D` never takes a start-point; every positional is a name.
        return ("branch", names) if names else None
    return None


# --------------------------------------------------------------------------
# Ground truth from git


def run_git(cwd, *argv):
    try:
        r = subprocess.run(["git", "-C", cwd] + list(argv), capture_output=True,
                           text=True, timeout=GIT_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        return None
    return r


def porcelain(cwd, paths, untracked=False, ignored=False):
    """Status lines that the destructive op would erase. None = fail open."""
    argv = ["status", "--porcelain", "--no-renames"]
    if untracked:
        argv.append("--untracked-files=all")
        if ignored:
            argv.append("--ignored")
    else:
        argv.append("--untracked-files=no")
    r = run_git(cwd, *(argv + ["--"] + list(paths)))
    if r is None or r.returncode != 0:
        return None
    lines = [ln for ln in r.stdout.splitlines() if ln.strip()]
    if untracked:
        keep = ("??",) + (("!!",) if ignored else ())
        lines = [ln for ln in lines if ln.startswith(keep)]
    return lines


def resolves(cwd, ref):
    r = run_git(cwd, "rev-parse", "--verify", "--quiet", ref + "^{commit}")
    return r is not None and r.returncode == 0


def is_ancestor(cwd, branch, of):
    r = run_git(cwd, "merge-base", "--is-ancestor", branch, of)
    return r is not None and r.returncode == 0


# --------------------------------------------------------------------------
# Decision


def fmt_lines(lines):
    shown = lines[:PORCELAIN_CAP]
    more = len(lines) - len(shown)
    body = "\n".join("  " + ln for ln in shown)
    if more > 0:
        body += "\n  ... +{} more".format(more)
    return body


def deny_text(command, cwd, headline, lines, alternatives):
    return ("DESTRUCTIVE GIT REFUSED: `{cmd}` in {cwd} -- {head}\n{lines}\n"
            "{alt} {esc}").format(cmd=command.strip(), cwd=cwd, head=headline,
                                  lines=fmt_lines(lines), alt=alternatives,
                                  esc=ESCAPE)


def decide_segment(seg_text, cwd, kind, detail):
    if kind == "checkout-ambiguous":
        # `checkout <x>` / `checkout <tree-ish> <paths>`: a ref is a switch
        # (git carries or refuses dirty changes itself); a non-ref that exists
        # under the cwd is a restore of that path.
        first = detail[0]
        if resolves(cwd, first):
            if len(detail) == 1:
                return None
            kind, detail = "tracked", detail[1:]
        elif os.path.lexists(os.path.join(cwd, first)):
            kind, detail = "tracked", detail
        else:
            return None
    if kind == "tracked":
        paths = list(detail)
        unresolved = [p for p in paths if "$" in p]
        scoped = bool(paths) and not unresolved
        lines = porcelain(cwd, paths if scoped else [])
        if not lines:
            return None
        if scoped:
            head = ("uncommitted changes under {} would be lost:"
                    .format(", ".join(paths)))
            alt = PATH_ALTERNATIVES
        elif unresolved:
            head = ("path {} is an unexpanded variable, so the whole tree was "
                    "checked; uncommitted changes would be lost:"
                    .format(", ".join(unresolved)))
            alt = PATH_ALTERNATIVES
        else:
            head = "uncommitted changes would be lost:"
            alt = WHOLE_TREE_ALTERNATIVES
        return deny_text(seg_text, cwd, head, lines, alt)
    if kind == "untracked":
        paths, ignored = detail["paths"], detail["ignored"]
        unresolved = [p for p in paths if "$" in p]
        lines = porcelain(cwd, [] if unresolved else paths, untracked=True,
                          ignored=ignored)
        if not lines:
            return None
        what = "untracked" + (" and ignored" if ignored else "")
        where = " under " + ", ".join(paths) if paths and not unresolved else ""
        head = "{} files{} would be deleted:".format(what, where)
        return deny_text(seg_text, cwd, head, lines, WHOLE_TREE_ALTERNATIVES)
    if kind == "stash":
        r = run_git(cwd, "stash", "list")
        if r is None or r.returncode != 0:
            return None
        entries = [ln for ln in r.stdout.splitlines() if ln.strip()]
        if not entries:
            return None
        if detail:
            entries = [e for e in entries if e.startswith(detail[0] + ":")] or entries
        head = "stash entries would be lost:"
        return deny_text(seg_text, cwd, head, entries, STASH_ALTERNATIVES)
    if kind == "branch":
        bases = [b for b in ("HEAD", "origin/main", "main") if resolves(cwd, b)]
        unmerged = []
        for name in detail:
            if not resolves(cwd, name):
                continue  # git reports the missing branch itself
            if not any(is_ancestor(cwd, name, b) for b in bases):
                r = run_git(cwd, "log", "--oneline", "-5", name)
                tip = (r.stdout.splitlines() if r and r.returncode == 0 else [])
                unmerged.append("{}: {}".format(name, tip[0] if tip else "?"))
        if not unmerged:
            return None
        head = ("branch not merged into {} -- its commits would become "
                "unreachable:".format("/".join(bases) or "HEAD"))
        return deny_text(seg_text, cwd, head, unmerged, BRANCH_ALTERNATIVES)
    return None


def check(hook_input):
    """Return a deny reason or None. Never raises (the caller fails open)."""
    if hook_input.get("tool_name") != "Bash":
        return None
    command = (hook_input.get("tool_input") or {}).get("command") or ""
    if not command or not re.search(r"\bgit\b", command):
        return None
    cwd = hook_input.get("cwd") or os.getcwd()
    if not os.path.isdir(cwd):
        return None
    cwd_known = True
    for _piped, seg in split_segments(strip_heredocs(command)):
        if seg.lstrip().startswith("#"):
            continue
        try:
            tokens = shlex.split(seg, comments=True)
        except ValueError:
            continue
        if not tokens:
            continue
        head = tokens[0]
        if head in {"cd", "pushd"}:
            if len(tokens) == 1:
                cwd, cwd_known = os.path.expanduser("~"), True
            elif len(tokens) == 2 and "$" not in tokens[1] and tokens[1] != "-":
                cwd = os.path.join(cwd, os.path.expanduser(tokens[1]))
                cwd_known = os.path.isdir(cwd)
            else:
                cwd_known = False
            continue
        if head == "popd":
            cwd_known = False
            continue
        if not cwd_known:
            continue
        args = git_head(tokens)
        if args is None:
            continue
        split = split_git_globals(args, cwd)
        if split is None:
            continue
        seg_cwd, sub, subargs = split
        if not os.path.isdir(seg_cwd):
            continue
        shape = classify(sub, subargs)
        if shape is None:
            continue
        reason = decide_segment(seg, os.path.normpath(seg_cwd), *shape)
        if reason:
            return reason
    return None


def project_ships_hook():
    root = os.environ.get("CLAUDE_PROJECT_DIR") or ""
    return bool(root) and os.path.isfile(
        os.path.join(root, ".claude", "hooks", HOOK_BASENAME))


def main(argv):
    if "--global" in argv and project_ships_hook():
        return 0  # the repo-scope entry fires; this scope stays silent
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


# --------------------------------------------------------------------------
# Self-test.  Two throwaway repos: DIRTY (tracked edit in a.txt, untracked
# scratch/tmp.log, a stash entry, a merged branch `merged` and an unmerged
# branch `wip`) and CLEAN (same history, nothing pending).  Every fixture is
# (name, command, repo, expect_deny, must_contain).


def _sh(cwd, *argv):
    subprocess.run(list(argv), cwd=cwd, check=True, capture_output=True)


def _git(cwd, *argv):
    _sh(cwd, "git", "-c", "user.name=fixture", "-c", "user.email=f@x",
        "-c", "commit.gpgsign=false", *argv)


def _make_repo(path, dirty):
    os.makedirs(path)
    _git(path, "init", "-q", "-b", "main")
    with open(os.path.join(path, "a.txt"), "w") as f:
        f.write("one\n")
    os.makedirs(os.path.join(path, "sub"))
    with open(os.path.join(path, "sub", "b.txt"), "w") as f:
        f.write("two\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "init")
    _git(path, "checkout", "-q", "-b", "merged")
    with open(os.path.join(path, "m.txt"), "w") as f:
        f.write("m\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "merged work")
    _git(path, "checkout", "-q", "main")
    _git(path, "merge", "-q", "--no-ff", "-m", "merge merged", "merged")
    _git(path, "checkout", "-q", "-b", "wip")
    with open(os.path.join(path, "w.txt"), "w") as f:
        f.write("w\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "wip work")
    _git(path, "checkout", "-q", "main")
    if dirty:
        with open(os.path.join(path, "a.txt"), "a") as f:
            f.write("edited\n")
        _git(path, "stash", "push", "-q", "-m", "kept")
        with open(os.path.join(path, "a.txt"), "a") as f:
            f.write("edited again\n")
        os.makedirs(os.path.join(path, "scratch"))
        with open(os.path.join(path, "scratch", "tmp.log"), "w") as f:
            f.write("x\n")


def _fixtures(dirty, clean):
    d, c = "DIRTY", "CLEAN"
    heredoc = ("cat > /dev/null <<'EOF'\n# git reset --hard\ngit clean -ffdx\n"
               "git checkout -- a.txt\ngit branch -D wip\ngit stash drop\n"
               "`git restore a.txt`\nEOF\necho done")
    return [
        # whole-tree
        ("reset --hard, dirty (deny)", "git reset --hard", d, True, "a.txt"),
        ("reset --hard HEAD~1, dirty (deny)", "git reset --hard HEAD~1", d, True, None),
        ("reset --hard, clean (silent)", "git reset --hard", c, False, None),
        ("reset --soft, dirty (silent)", "git reset --soft HEAD~1", d, False, None),
        ("reset --merge, dirty (deny)", "git reset --merge", d, True, None),
        ("checkout -f, dirty (deny)", "git checkout -f main", d, True, None),
        ("checkout -f, clean (silent)", "git checkout -f main", c, False, None),
        ("checkout branch, dirty (silent: git decides)", "git checkout wip", d, False, None),
        ("checkout -b, dirty (silent)", "git checkout -b feature", d, False, None),
        # clean
        ("clean -ffdx, dirty (deny, lists scratch)", "git clean -ffdx", d, True, "scratch/tmp.log"),
        ("clean -fd, clean tree (silent)", "git clean -fd", c, False, None),
        ("clean -n, dirty (silent)", "git clean -n -d", d, False, None),
        ("clean -nfd bundled, dirty (silent)", "git clean -nfd", d, False, None),
        ("clean without -f, dirty (silent: git refuses)", "git clean -d", d, False, None),
        ("clean -f -- scratch, dirty (deny, scoped)", "git clean -f -- scratch", d, True, "under scratch"),
        ("clean -f -- sub, dirty (silent: nothing untracked there)", "git clean -f -- sub", d, False, None),
        # path-scoped (D3)
        ("checkout -- dirty path (deny)", "git checkout -- a.txt", d, True, "git diff -- <path>"),
        ("checkout -- clean path, dirty tree (silent)", "git checkout -- sub/b.txt", d, False, None),
        ("checkout -- dirty path, clean tree (silent)", "git checkout -- a.txt", c, False, None),
        ("checkout -- ., dirty (deny)", "git checkout -- .", d, True, None),
        ("checkout HEAD -- dirty path (deny)", "git checkout HEAD -- a.txt", d, True, None),
        ("checkout <path> without --, dirty (deny)", "git checkout a.txt", d, True, None),
        ("checkout HEAD <path> without --, dirty (deny)", "git checkout HEAD a.txt", d, True, None),
        ("checkout -q -- dirty path (deny)", "git checkout -q -- a.txt", d, True, None),
        ("restore dirty path (deny)", "git restore a.txt", d, True, None),
        ("restore clean path, dirty tree (silent)", "git restore sub/b.txt", d, False, None),
        ("restore --staged, dirty (silent: index only)", "git restore --staged a.txt", d, False, None),
        ("restore --staged --worktree, dirty (deny)", "git restore --staged --worktree a.txt", d, True, None),
        ("restore --source=HEAD~1 dirty path (deny)", "git restore --source=HEAD~1 a.txt", d, True, None),
        ("restore with no path, dirty (silent: git refuses)", "git restore", d, False, None),
        ("for-loop with \"$F\", dirty (deny via whole-tree fallback)",
         'for F in a.txt; do git checkout -- "$F"; done', d, True, "unexpanded"),
        ("for-loop with \"$F\", clean (silent)",
         'for F in a.txt; do git checkout -- "$F"; done', c, False, None),
        # stash
        ("stash drop with entries (deny)", "git stash drop", d, True, "kept"),
        ("stash clear with entries (deny)", "git stash clear", d, True, None),
        ("stash drop, empty stash (silent)", "git stash drop", c, False, None),
        ("stash push, dirty (silent)", "git stash push -u", d, False, None),
        # branch -D
        ("branch -D merged (silent)", "git branch -D merged", d, False, None),
        ("branch -D unmerged (deny)", "git branch -D wip", c, True, "wip"),
        ("branch --delete --force unmerged (deny)", "git branch --delete --force wip", c, True, None),
        ("branch -d unmerged (silent: git refuses)", "git branch -d wip", c, False, None),
        ("branch -D nonexistent (silent: git reports it)", "git branch -D nope", c, False, None),
        ("branch -D merged + unmerged (deny names only wip)", "git branch -D merged wip", c, True, "wip"),
        # cwd tracking
        ("cd sub && reset --hard, dirty (deny)", "cd sub && git reset --hard", d, True, None),
        ("cd sub && checkout -- b.txt, dirty (silent: b.txt clean)", "cd sub && git checkout -- b.txt", d, False, None),
        ("git -C sub reset --hard, dirty (deny)", "git -C sub reset --hard", d, True, None),
        ("cd elsewhere (nonexistent) then reset (silent: fail open)", "cd /nonexistent-dir-xyz && git reset --hard", d, False, None),
        ("cd \"$DIR\" then reset (silent: cwd unknown)", 'cd "$DIR" && git reset --hard', d, False, None),
        ("--work-tree override (silent: fail open)", "git --work-tree=/tmp reset --hard", d, False, None),
        # prose and non-commands
        ("heredoc body with every shape, dirty (silent)", heredoc, d, False, None),
        ("comment line, dirty (silent)", "# git reset --hard\nls", d, False, None),
        ("trailing comment, dirty (deny: the command is live)", "git reset --hard  # discard", d, True, None),
        ("echo mention, dirty (silent)", 'echo "run git reset --hard later"', d, False, None),
        ("single-quoted backtick mention, dirty (silent)", "echo 'see `git clean -ffdx`'", d, False, None),
        ("backtick substitution, dirty (deny: it executes)", "echo `git reset --hard`", d, True, None),
        ("chained after &&, dirty (deny)", "cargo test && git reset --hard", d, True, None),
        ("chained after ||, dirty (deny)", "cargo test || git checkout -- a.txt", d, True, None),
        ("not git at all (silent)", "cargo build --release", d, False, None),
        ("git status (silent)", "git status --short", d, False, None),
        ("git log mentioning reset (silent)", "git log --oneline --grep='reset --hard'", d, False, None),
        ("garbage: unbalanced quote (silent)", "git reset --hard 'oops", d, False, None),
        # The measured bypass (first user-scope probe, 2026-09-17): a Bash-tool
        # `! git ...` is bash's exit-status negation, not the operator escape.
        ("bang-prefixed in the tool call, dirty (deny)", "! git reset --hard", d, True, "HUMAN"),
        ("bang-prefixed clean -f -- path, dirty (deny)", "! git clean -f -- scratch/tmp.log", d, True, None),
        ("if git reset --hard; then (deny)", "if git reset --hard; then echo ok; fi", d, True, None),
        ("exec git reset --hard (deny)", "exec git reset --hard", d, True, None),
        ("bang-prefixed, clean tree (silent)", "! git reset --hard", c, False, None),
    ]


def run_tests():
    import shutil
    import tempfile
    root = tempfile.mkdtemp(prefix="git-guard-")
    failures = 0
    try:
        dirty = os.path.join(root, "dirty")
        clean = os.path.join(root, "clean")
        _make_repo(dirty, dirty=True)
        _make_repo(clean, dirty=False)
        repos = {"DIRTY": dirty, "CLEAN": clean}
        for name, cmd, repo, expect_deny, must in _fixtures(dirty, clean):
            hook_input = {"tool_name": "Bash", "cwd": repos[repo],
                          "tool_input": {"command": cmd}}
            reason = check(hook_input)
            ok = (reason is not None) == expect_deny
            if ok and reason is not None:
                envelope = json.loads(json.dumps({"hookSpecificOutput": {
                    "hookEventName": "PreToolUse", "permissionDecision": "deny",
                    "permissionDecisionReason": reason}}))
                ok = (envelope["hookSpecificOutput"]["permissionDecision"] == "deny"
                      and "! git" in reason)
                if ok and must:
                    ok = must in reason
            print("{} {}".format("PASS" if ok else "FAIL", name))
            if not ok:
                failures += 1
                print("     denied={} expected deny={}".format(reason is not None, expect_deny))
                if reason:
                    print("     reason: {}".format(reason))
        # Tree intact: the checks themselves never mutate.
        edited = open(os.path.join(dirty, "a.txt")).read()
        if "edited again" not in edited:
            print("FAIL fixture repo mutated by the checks")
            failures += 1
        else:
            print("PASS fixture repos untouched by the checks")
        # Non-Bash / malformed input never denies.
        for name, hook_input in [
            ("missing tool_name (silent)", {"tool_input": {"command": "git reset --hard"}, "cwd": dirty}),
            ("Edit tool (silent)", {"tool_name": "Edit", "tool_input": {"file_path": "x"}, "cwd": dirty}),
            ("cwd not a repo (silent)", {"tool_name": "Bash", "cwd": root, "tool_input": {"command": "git reset --hard"}}),
            ("cwd missing key (silent, no crash)", {"tool_name": "Bash", "tool_input": {"command": "git status"}}),
        ]:
            r = check(hook_input)
            print("{} {}".format("PASS" if r is None else "FAIL", name))
            failures += r is not None
        # --global dedup: a project that ships this file makes the user-scope
        # entry exit before reading stdin; one that does not lets it run.
        me = os.path.abspath(__file__)
        ships = os.path.join(root, "ships", ".claude", "hooks")
        os.makedirs(ships)
        shutil.copy(me, os.path.join(ships, HOOK_BASENAME))
        shutil.copy(os.path.join(os.path.dirname(me), "shellsplit.py"), ships)
        payload = json.dumps({"tool_name": "Bash", "cwd": dirty,
                              "tool_input": {"command": "git reset --hard"}})
        for name, project, expect_out in [
            ("--global with project copy present (silent: dedup)", os.path.join(root, "ships"), False),
            ("--global with no project copy (deny)", os.path.join(root, "bare"), True),
        ]:
            env = dict(os.environ, CLAUDE_PROJECT_DIR=project)
            r = subprocess.run([sys.executable, me, "--global"], input=payload,
                               capture_output=True, text=True, env=env)
            got = '"deny"' in r.stdout
            ok = r.returncode == 0 and got == expect_out
            print("{} {}".format("PASS" if ok else "FAIL", name))
            failures += not ok
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("{} failure(s)".format(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main(sys.argv[1:]))
