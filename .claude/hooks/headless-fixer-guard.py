#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The headless fixer's guard: a PreToolUse hook on Bash, wired in
# .claude/settings.json and routed for Codex by .codex/hooks/pre_tool_use.py.
#
# WHY.  A builder runs the local round's fixer itself, as ONE fixed headless
# command (.claude/skills/review-round/SKILL.md, step 1; docs/build/
# review-process.md).  That child is a model with Edit and Write in the
# builder's worktree, and it needs `git diff` to see the range.  Two refusals
# keep it to that:
#
#   (i)  every session in this repo: a `claude` call runs only as the fixed
#        command, `claude --version`, or `claude plugin test|validate <path>`
#        with an in-repo path that does not start with `-`.  The allowed forms
#        match the WHOLE command, so nothing chains onto them, and the fixed
#        command runs only from the project root (CLAUDE_PROJECT_DIR; the Bash
#        tool keeps an earlier `cd`, and a child started elsewhere may not load
#        this checkout's settings).  Where CLAUDE_PROJECT_DIR is unset the
#        fixed form is refused; the Codex adapter (.codex/hooks) sets none.
#        Anything else is a claude call when, after heredoc bodies (shellsplit.
#        strip_heredocs), single-quoted spans (`$'..'` too), double-quoted
#        spans holding no `$(` or backtick, and comments (shellsplit.
#        comment_starts) are removed, the text holds the word
#        `claude` or `claude.exe` (any case: macOS finds `CLAUDE` too) or the
#        @anthropic-ai/claude-code package name.  The word's edges are the
#        text's ends, whitespace and ;&|()`<> on both sides, plus =/\{}! before
#        it.  Command position was a list chase (round 1 found 25+ wrapper,
#        option, runner and expansion shapes past it); the word scan catches
#        those shapes, not every spelling of the word (the residuals below),
#        at the cost of refusing an unquoted bare `claude` used as text
#        (`echo claude`, `git log --grep claude`), whose deny text says to
#        single-quote it.  Not refused: `.claude/` paths, CLAUDE.md, the model
#        id `claude-opus-5-5`, quoted text and heredoc bodies.  The head after
#        env assignments and wrappers (as git-destructive-guard.py finds `git`)
#        is still read, which also catches a quoted or escaped head (`"claude"`,
#        `\claude`; not `$'claude'` or `$"claude"`, residuals), and `npx`,
#        `bunx`, `pnpm dlx` and `yarn dlx` naming the
#        package as a quoted token.  When the program at command position runs
#        a quoted argument as a command (eval, bash|sh|zsh with -c among the
#        options before any option's value, env with -S or --split-string),
#        the quoted text is scanned too.
#   (ii) only while PROXENOS_HEADLESS_FIXER=1 (the fixed command sets it for
#        its child): a POSITIVE form.  The first token is `git`; then diff, log
#        or show; then the pins: `--no-ext-diff --no-textconv` for diff, plus
#        `--no-show-signature` for log and show.  git diff takes exactly two
#        revs (A..B, A...B, or A B; each a 7-40 hex sha or HEAD with ~N/^N), so
#        no work-tree or index diff runs.  Every later `-` token is on the
#        allowed list (git accepts unambiguous prefixes of long options, so a
#        ban list would leak).  log and show also need `--oneline` or a
#        `--format=`, and every `--format=` value holds a `%`: a bare log or
#        show uses the config's format.pretty, and a value with no `%` is a
#        builtin or a config alias (pretty.<name>), either of which can hold
#        `%G`; git never reads a value with a `%` as an alias (measured: git
#        2.54 rejects the key pretty.%H).  Every placeholder is on a closed
#        list, the ones needed to read a range: %H %h %P %p %s %b %B %ad %cd
#        %d %n %% (rr-hf-r3-triage-1).  Anything else is refused: a modifier
#        (`%-`, `%+`, `% `), a colour, `%(..)`, any `%G`, a name or email
#        placeholder, a `%` with nothing after it.  A ban list leaked: git
#        reads a `%` after a modifier as a new placeholder (measured, git
#        2.54: `%-%H` prints the hash), so `%-%GG` ran the signature program.
#        The command uses a fixed character set
#        (no quotes, `$`, backtick, `;`, `&`, `|`, `<`, `>`, `(`, `)`,
#        backslash, tab or newline).  The marker only narrows.
#
# FAILURE.  (i) fails OPEN like the other guards (an unparseable segment is
# skipped).  (ii) fails CLOSED: with the marker set, unreadable input or an
# exception denies.
#
# WHAT IT DOES NOT CATCH (named residuals, not fixtures).  (i) reads the typed
# command only.  These pass: claude inside a quoted string the shell does not
# run as a command (`cl"au"de` as an argument, a quoted string
# given to another interpreter: `python3 -c`, `xargs sh -c`); a glob (`claud?`, `[c]laude`); a variable set in an earlier
# command or from a quoted string (`C='claude'; $C`); an alias or function;
# and a script that starts claude itself (tools/offload/offload.mjs,
# tools/m910/run-mjolnir.sh); and the word spelled so that an edge is not one
# the scan lists (round 2, residuals by ruling rr-hf-design-c-1): next to an
# expansion (`claude$X`, `claude${X}`, `$1claude`), in a brace expansion
# (`{claude,-p,x}`, `cl{a,}ude`), or escaped behind a wrapper or option the
# head read does not skip (`stdbuf -oL c\laude`).  Round 3 (rr-hf-r3-triage-1)
# named more: a `$'..'` or `$".."` head (`$'claude' -p x`); a backslash-newline
# inside the word; a quote nested inside `"$(..)"` or `"${..}"`, which puts the
# quote tracking out of step; a `#` after a case pattern's `)` or an arithmetic
# `))`, which bash reads as a comment and the scan does not; a `#` inside
# `${..}` or backticks, which the scan reads as one; a shell's -c after an
# option's value (`bash -o pipefail -c`); and the native install run by its
# path (`~/.local/share/claude/versions/<version>`).  (i) guards a session that
# already holds full Bash against a mistake, and such a session can run a
# script anyway; the fixer's boundary is (ii), a positive form over a fixed
# character set that fails closed.  (ii): core.pager (no tty under the Bash tool, so no pager
# runs); this hook file or python3 missing (the settings wrapper exits 0; both
# are outside the fixer's reach, which excludes `.claude/` and has no rm); and
# a git config the fixer wrote.  Measured (M9, 2026-12-06, CLI 2.1.337, -p
# under acceptEdits, a linked worktree): the CLI's own sensitive-file check
# refused both an Edit and a Write of the worktree's `.git` file, and it was
# unchanged.  Paths under the gitdir lie outside the cwd, at the boundary M5
# and M6b measured; writing them directly is not measured.  Such a config can
# still name gpg.program, include.path or mailmap.file; with the pins and the
# format list, no allowed form runs the diff driver, textconv, the signature
# program or the pager, and no allowed placeholder prints a name or email,
# which a mailmap rewrites.
#
# Self-test (pure; no git, no model):
#   python3 .claude/hooks/headless-fixer-guard.py --test

import json
import os
import re
import shlex
import subprocess
import sys

from shellsplit import (WRAPPER_VALUE_OPTS, command_head, comment_starts,
                        split_segments, strip_heredocs)

MARKER = "PROXENOS_HEADLESS_FIXER"

# The fixed command, BASE its only slot (a full 40-hex sha).
FIXED_HEAD = (
    'env -u CLAUDE_CODE_MESSAGING_SOCKET -u CLAUDE_CODE_MESSAGING_TOKEN '
    'PROXENOS_HEADLESS_FIXER=1 claude -p "/code-review medium --fix ')
FIXED_TAIL = (
    '...HEAD" --model claude-opus-5-5 --permission-mode acceptEdits '
    '--strict-mcp-config --tools "Read,Grep,Glob,Edit,Write,Bash" '
    '--allowedTools "Bash(git diff:*),Bash(git log:*),Bash(git show:*)" '
    '--disallowedTools "Workflow,ScheduleWakeup,ReportFindings,SendMessage,'
    'ListAgents" < /dev/null')
FIXED = re.compile(re.escape(FIXED_HEAD) + r"[0-9a-f]{40}" + re.escape(FIXED_TAIL))
PLUGIN = re.compile(r"claude plugin (?:test|validate) ([A-Za-z0-9._/][A-Za-z0-9._/-]*)")
PACKAGE = re.compile(r"@anthropic-ai/claude-code(?:@\S+)?")
PACKAGE_TEXT = re.compile(r"@anthropic-ai/claude-code", re.I)
CLAUDE_WORD = re.compile(r"(?:^|(?<=[\s;&|()`<>=/\\{}!]))claude(?:\.exe)?(?=$|[\s;&|()`<>])",
                         re.I)

OK_CHARS = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"
               "0123456789 ._/:^~@=,+%-")
PINS = {"diff": ["--no-ext-diff", "--no-textconv"],
        "log": ["--no-ext-diff", "--no-textconv", "--no-show-signature"],
        "show": ["--no-ext-diff", "--no-textconv", "--no-show-signature"]}
ALLOWED_FLAGS = {"--stat", "--name-only", "--name-status", "-p", "--patch",
                 "--oneline", "--", "-n"}
ALLOWED_PATTERNS = (re.compile(r"-U[0-9]{1,4}"), re.compile(r"--unified=[0-9]{1,4}"),
                    re.compile(r"--format=[A-Za-z0-9%:._,+@-]+"),
                    re.compile(r"-n[0-9]{1,6}"), re.compile(r"--max-count=[0-9]{1,6}"))
REV_TXT = r"(?:[0-9a-f]{7,40}|HEAD)(?:[~^][0-9]{0,3})*"
REV = re.compile(REV_TXT)
RANGE = re.compile(REV_TXT + r"\.{2,3}" + REV_TXT)

ACTOR_I = "proxenos headless-fixer guard, refusal (i) (every session in this repo)"
ACTOR_II = ("proxenos headless-fixer guard, refusal (ii) (the headless fixer, "
            "PROXENOS_HEADLESS_FIXER=1)")
FORM_II = ("git diff --no-ext-diff --no-textconv <two revs> [allowed flags] "
           "[-- paths], or git log|show --no-ext-diff --no-textconv "
           "--no-show-signature, then --oneline or --format=<a value with "
           "%H %h %P %p %s %b %B %ad %cd %d %n %% only>, [allowed flags] [revs] "
           "[-- paths]")


def marker_set():
    return os.environ.get(MARKER) == "1"


# --------------------------------------------------------------------------
# (ii): the fixer's positive git form


# The placeholders a --format= value may hold (rr-hf-r3-triage-1): an allow-list,
# since a ban list leaked (`%-%GG`).  Two-letter ones are tried first.
FORMAT_PLACEHOLDERS = ("ad", "cd", "H", "h", "P", "p", "s", "b", "B", "d", "n", "%")


def format_refusal(value):
    """Why a --format= value is refused, or None."""
    if "%" not in value:
        return ("a --format= value with no % (a builtin or a config alias "
                "pretty.<name>, which can run the signature program)")
    i = 0
    while i < len(value):
        if value[i] != "%":
            i += 1
            continue
        for ph in FORMAT_PLACEHOLDERS:
            if value.startswith(ph, i + 1):
                i += 1 + len(ph)
                break
        else:
            return ("a --format placeholder outside the allowed set (%s)"
                    % " ".join("%" + p for p in FORMAT_PLACEHOLDERS))
    return None


def fixer_refusal(cmd):
    """Return why the command is outside (ii)'s form, or None."""
    if not cmd or any(ch not in OK_CHARS for ch in cmd):
        return ("a character outside the allowed set (no quotes, backtick, $, ;, "
                "&, |, <, >, (, ), backslash, tab or newline)")
    toks = cmd.split(" ")
    if "" in toks:
        return "an empty token (a doubled, leading or trailing space)"
    if toks[0] != "git" or len(toks) < 2 or toks[1] not in PINS:
        return "not git diff, log or show"
    pins = PINS[toks[1]]
    if toks[2:2 + len(pins)] != pins:
        return "the pins must come first: " + " ".join(pins)
    revs, after_dd = [], False
    for t in toks[2 + len(pins):]:
        if after_dd:
            continue  # paths after "--"
        if t == "--":
            after_dd = True
            continue
        if not t.startswith("-"):
            revs.append(t)
            continue
        if t in ALLOWED_FLAGS or t in pins or any(p.fullmatch(t) for p in ALLOWED_PATTERNS):
            if t.startswith("--format="):
                why = format_refusal(t[len("--format="):])
                if why:
                    return why
            continue
        return "an option not on the allowed list: " + t
    shown = [t for t in toks[2 + len(pins):] if t == "--oneline" or t.startswith("--format=")]
    if toks[1] in ("log", "show") and not shown:
        return ("git %s needs --oneline or a --format= with a %% (a bare one uses "
                "the config's format.pretty)" % toks[1])
    if toks[1] == "diff":
        ok = ((len(revs) == 1 and RANGE.fullmatch(revs[0]))
              or (len(revs) == 2 and all(REV.fullmatch(r) for r in revs)))
        if not ok:
            return ("git diff needs exactly two revs (A..B, A...B, or A B; a 7-40 "
                    "hex sha or HEAD, with ~N or ^N)")
    return None


# --------------------------------------------------------------------------
# (i): a claude call, anywhere in the repo


def project_root(hook_input):
    return os.environ.get("CLAUDE_PROJECT_DIR") or hook_input.get("cwd") or os.getcwd()


def in_repo_path(path, hook_input):
    if ".." in path.split("/"):
        return False
    root = os.path.normpath(project_root(hook_input))
    cwd = hook_input.get("cwd") or os.getcwd()
    full = os.path.normpath(os.path.join(cwd, path))
    return full == root or full.startswith(root + os.sep)


def at_project_root(hook_input):
    """The fixed form runs only from the project root, so its child loads this
    checkout's settings and with them refusal (ii) (rr-hf-r2-triage-1): the
    Bash tool keeps a `cd` from an earlier call.  Unset CLAUDE_PROJECT_DIR
    refuses."""
    root = os.environ.get("CLAUDE_PROJECT_DIR")
    cwd = hook_input.get("cwd")
    return bool(root and cwd) and os.path.realpath(cwd) == os.path.realpath(root)


def allowed_claude_form(command, hook_input):
    cmd = command.strip()
    if FIXED.fullmatch(cmd):
        return at_project_root(hook_input)
    if cmd == "claude --version":
        return True
    m = PLUGIN.fullmatch(cmd)
    return bool(m) and in_repo_path(m.group(1), hook_input)


def unquoted_text(command):
    """The command with single-quoted spans (`$'..'` too, where `\\'` does not
    close it), double-quoted spans holding no `$(` or backtick, and comments
    (shellsplit.comment_starts) removed; heredoc bodies are already gone.  A
    kept double-quoted span loses only its quote marks."""
    out = []
    parens = []  # "(" for a plain subshell, "$" for $( <( >(
    plain_close = False
    i, n = 0, len(command)
    while i < n:
        c = command[i]
        closed_plain, plain_close = plain_close, False
        if c == "\\" and i + 1 < n:
            out.append(command[i:i + 2])
            i += 2
        elif command.startswith("$'", i):
            j = i + 2
            while j < n and command[j] != "'":
                j += 2 if command[j] == "\\" else 1
            i = j + 1
        elif c == "'":
            j = command.find("'", i + 1)
            i = n if j < 0 else j + 1
        elif c == '"':
            j = i + 1
            while j < n and command[j] != '"':
                j += 2 if command[j] == "\\" else 1
            span = command[i + 1:j]
            if "$(" in span or "`" in span:
                out.append(span)
            i = j + 1
        elif c == "#" and comment_starts(command, i, closed_plain):
            j = command.find("\n", i)
            i = n if j < 0 else j
        else:
            if c == "(":
                parens.append("$" if i and command[i - 1] in "$<>" else "(")
            elif c == ")":
                plain_close = bool(parens) and parens.pop() == "("
            out.append(c)
            i += 1
    return "".join(out)


SHELLS = ("bash", "sh", "zsh")


def runs_quoted_text(tokens):
    """Whether the program at command position runs a quoted argument as a
    command: eval, bash|sh|zsh with -c (alone or in a bundle such as -lc), or
    env with -S or --split-string (rr-hf-r2-triage-1).  A -c or -S anywhere
    else does not count (`git -c x=y`, `git commit -S`)."""
    found = command_head(tokens)
    head = len(tokens) - len(found[1]) - 1 if found else len(tokens)
    for k in range(head):  # env in the wrapper run: command_head skips its -S value
        if tokens[k].rsplit("/", 1)[-1] != "env":
            continue
        j = k + 1
        while j < head and tokens[j].startswith("-") and tokens[j] != "--":
            opt = tokens[j]
            if (opt.startswith("--split-string")
                    or (re.fullmatch(r"-[A-Za-z]+", opt) and "S" in opt)
                    or opt.startswith("-S")):
                return True
            j += 2 if opt in WRAPPER_VALUE_OPTS["env"] else 1
    if not found:
        return False
    name, args = found
    if name == "eval":
        return True
    if name in SHELLS:
        for a in args:
            if not a.startswith("-") or a == "--":
                break
            if re.fullmatch(r"-[A-Za-z]*c[A-Za-z]*", a):
                return True
    return False


def scan_quoted(stripped):
    """Whether any segment of the (heredoc-stripped) command runs quoted text."""
    for _piped, seg in split_segments(stripped):
        try:
            tokens = shlex.split(seg, comments=True)
        except ValueError:
            continue
        if tokens and runs_quoted_text(tokens):
            return True
    return False


def claude_word(command):
    """The unquoted line holding the word claude or the package name, or None.
    When a segment runs quoted text (runs_quoted_text), quoted spans are
    scanned too, their quote marks read as spaces."""
    stripped = strip_heredocs(command)
    text = (re.sub(r"[\'\"]", " ", stripped) if scan_quoted(stripped)
            else unquoted_text(stripped))
    for line in text.split("\n"):
        if CLAUDE_WORD.search(line) or PACKAGE_TEXT.search(line):
            return line.strip()
    return None


def claude_segment(command):
    """The first segment whose head runs claude, or None."""
    for _piped, seg in split_segments(strip_heredocs(command)):
        if seg.lstrip().startswith("#"):
            continue
        try:
            tokens = shlex.split(seg, comments=True)
        except ValueError:
            continue  # fail open, like the other guards
        found = command_head(tokens)
        if found is None:
            continue
        name, args = found
        if name.lower() in ("claude", "claude.exe"):
            return seg
        runner = name in ("npx", "bunx") or (name in ("pnpm", "yarn") and args[:1] == ["dlx"])
        if runner and any(PACKAGE.fullmatch(a) for a in args):
            return seg
    return None


# --------------------------------------------------------------------------


def check(hook_input):
    """Return a deny reason or None."""
    if hook_input.get("tool_name") != "Bash":
        return None
    command = (hook_input.get("tool_input") or {}).get("command")
    if marker_set():
        try:
            why = fixer_refusal(command) if isinstance(command, str) else "no command string"
        except Exception:
            why = "the guard could not read the command"
        if why:
            return "%s: refused, %s. Only this form may run: %s." % (ACTOR_II, why, FORM_II)
        return None
    if not isinstance(command, str) or not command:
        return None
    try:
        if allowed_claude_form(command, hook_input):
            return None
        seg = claude_segment(command) or claude_word(command)
    except Exception:
        return None  # (i) fails open
    if seg is None:
        return None
    return ("%s: `%s` runs claude, or names it unquoted. A session in this repo "
            "may run only the fixed headless-fixer command (.claude/skills/"
            "review-round/SKILL.md, step 1), `claude --version`, or `claude plugin "
            "test|validate <in-repo path>`, each as the whole command; any unquoted "
            "word claude or claude.exe, or the package name, counts as a call. If "
            "the word is only text (a grep pattern, a message), single-quote it. A "
            "claude run needs its own ruled exception: report the refusal, do not "
            "retry it in another form." % (ACTOR_I, seg))


def main(argv):
    try:
        reason = check(json.load(sys.stdin))
    except Exception:
        reason = ("%s: refused, the guard could not read its input." % ACTOR_II
                  if marker_set() else None)
    if reason:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }}))
    return 0


# --------------------------------------------------------------------------
# Self-test.  Rows: (expect, marker, command).  "deny" or "allow"; marker 1
# sets PROXENOS_HEADLESS_FIXER=1 for the row.  CLAUDE_PROJECT_DIR is ROOT.

ROOT = "/repo"
B = "52fba5ce76fa394c2998ca92ef2a19ec341f4cd5"
FIX = FIXED_HEAD + B + FIXED_TAIL
PKG = "@anthropic-ai/claude-code"


def _without(text, part):
    assert part in text, part
    return text.replace(part, "", 1)


def _swap(text, old, new):
    assert old in text, old
    return text.replace(old, new, 1)


ROWS_I = [
    # allowed forms
    ("allow", 0, FIX),
    ("allow", 0, "  " + FIX + " "),
    ("allow", 0, "claude --version"),
    ("allow", 0, "claude plugin test .claude/skills/flush-state"),
    ("allow", 0, "claude plugin validate .claude/skills/flush-state"),
    ("allow", 0, "claude plugin test /repo/.claude/skills/flush-state"),
    # near misses that are not a claude call
    ("allow", 0, "ls"),
    ("allow", 0, "/usr/bin/env ls"),
    ("allow", 0, "git log --grep 'claude'"),
    ("allow", 0, "echo 'claude'"),
    ("allow", 0, 'grep -rn "claude" docs'),
    ("allow", 0, "cat ~/.claude/settings.json"),
    ("allow", 0, "ls .claude/hooks && cat CLAUDE.md"),
    ("allow", 0, "git log --grep=claude-opus-5-5"),
    ("allow", 0, "cat ~/claude.json"),
    ("allow", 0, "ls  # claude is not run here"),
    ("allow", 0, 'git commit -m "run claude -p later"'),
    ("allow", 0, "cat > f.md <<'EOF'\nclaude -p hi\nEOF"),
    ("allow", 0, "npx prettier --check docs"),
    ("allow", 0, "pnpm install"),
    ("allow", 0, "yarn add '" + PKG + "'"),
    # other claude calls
    ("deny", 0, "claude"),
    ("deny", 0, "claude --help"),
    ("deny", 0, "claude -p hi"),
    ("deny", 0, "claude --version --verbose"),
    ("deny", 0, "claude plugin install x"),
    ("deny", 0, "claude plugin test /tmp/x"),
    ("deny", 0, "claude plugin test ../x"),
    ("deny", 0, "claude plugin test .claude/../../x"),
    ("deny", 0, "claude plugin test 'a b'"),
    ("deny", 0, "claude plugin test .claude/skills/flush-state; ls"),
    ("deny", 0, "/usr/local/bin/claude -p hi"),
    ("deny", 0, "~/.local/bin/claude -p hi"),
    ("deny", 0, "env FOO=1 claude -p hi"),
    ("deny", 0, "FOO=1 claude -p hi"),
    ("deny", 0, "timeout 600 claude -p hi"),
    ("deny", 0, "nohup claude -p hi"),
    ("deny", 0, "env -i claude -p hi"),
    ("deny", 0, "env -u X claude -p hi"),
    ("deny", 0, "sudo -u u claude -p hi"),
    ("deny", 0, "nice -n 5 claude -p hi"),
    ("deny", 0, "/usr/bin/env claude -p hi"),
    ("deny", 0, "/usr/bin/sudo claude -p hi"),
    ("deny", 0, "/usr/bin/timeout 5 claude -p hi"),
    ("deny", 0, "ls && claude -p hi"),
    ("deny", 0, "echo hi | claude -p x"),
    # the fixed command, altered
    ("deny", 0, _without(FIX, "-u CLAUDE_CODE_MESSAGING_SOCKET ")),
    ("deny", 0, _without(FIX, "-u CLAUDE_CODE_MESSAGING_TOKEN ")),
    ("deny", 0, _without(FIX, "PROXENOS_HEADLESS_FIXER=1 ")),
    ("deny", 0, _swap(FIX, "PROXENOS_HEADLESS_FIXER=1", "PROXENOS_HEADLESS_FIXER=0")),
    ("deny", 0, _swap(FIX, "acceptEdits", "bypassPermissions")),
    ("deny", 0, _without(FIX, "--permission-mode acceptEdits ")),
    ("deny", 0, _swap(FIX, "--strict-mcp-config", "--strict-mcp-config --dangerously-skip-permissions")),
    ("deny", 0, _without(FIX, "--strict-mcp-config ")),
    ("deny", 0, _swap(FIX, "--strict-mcp-config", "--strict-mcp-config --mcp-config x.json")),
    ("deny", 0, _without(FIX, '--tools "Read,Grep,Glob,Edit,Write,Bash" ')),
    ("deny", 0, _swap(FIX, '--tools "Read,Grep,Glob,Edit,Write,Bash"', "--tools default")),
    ("deny", 0, _swap(FIX, "Write,Bash\"", "Write,Bash,Task\"")),
    ("deny", 0, _swap(FIX, "Write,Bash\"", "Write\"")),
    ("deny", 0, _swap(FIX, "Bash(git show:*)", "Bash(git show:*),Bash(ls:*)")),
    ("deny", 0, _without(FIX, '--allowedTools "Bash(git diff:*),Bash(git log:*),Bash(git show:*)" ')),
    ("deny", 0, _swap(FIX, '"Workflow,', '"')),
    ("deny", 0, _swap(FIX, "ScheduleWakeup,", "")),
    ("deny", 0, _swap(FIX, "ReportFindings,", "")),
    ("deny", 0, _swap(FIX, "SendMessage,", "")),
    ("deny", 0, _swap(FIX, ",ListAgents", "")),
    ("deny", 0, _without(FIX, " < /dev/null")),
    ("deny", 0, _swap(FIX, "claude-opus-5-5", "claude-haiku-5-5")),
    ("deny", 0, _swap(FIX, B, B[:12])),
    ("deny", 0, _swap(FIX, B, B.upper())),
    ("deny", 0, _swap(FIX, B, "$(git merge-base origin/main HEAD)")),
    ("deny", 0, _swap(FIX, B, "main")),
    ("deny", 0, FIX + "; ls"),
    ("deny", 0, FIX + " && ls"),
    ("deny", 0, "ls; " + FIX),
    # package runners
    ("deny", 0, "npx " + PKG + " -p hi"),
    ("deny", 0, "npx -y " + PKG + "@latest -p hi"),
    ("deny", 0, "bunx " + PKG + " -p hi"),
    ("deny", 0, "pnpm dlx " + PKG + " -p hi"),
    ("deny", 0, "yarn dlx " + PKG + " -p hi"),
    # rr-hf-r1-triage-1 (design B): an unquoted word claude, or the package name
    ("deny", 0, "git log --grep claude"),
    ("deny", 0, "echo claude"),
    ("deny", 0, "yarn add " + PKG),
    ("deny", 0, "claude plugin test --help"),
    ("deny", 0, "claude plugin validate -x"),
    # round 1's shapes past command position: wrapper options
    ("deny", 0, "sudo --user root claude -p x"),
    ("deny", 0, "sudo -iu root claude -p x"),
    ("deny", 0, "sudo -R / claude -p x"),
    ("deny", 0, "nice --adjustment 5 claude -p x"),
    ("deny", 0, "timeout -s KILL 5 claude -p x"),
    ("deny", 0, "timeout --signal KILL 5 claude -p x"),
    ("deny", 0, "timeout 1.5 claude -p x"),
    ("deny", 0, "caffeinate -i claude -p x"),
    ("deny", 0, "caffeinate -t 5 claude -p x"),
    ("deny", 0, "time -p claude -p x"),
    ("deny", 0, "command -p claude -p x"),
    ("deny", 0, "exec -a n claude -p x"),
    ("deny", 0, "nohup -- claude -p x"),
    # unlisted wrappers, a redirection first, elif
    ("deny", 0, "noglob claude -p x"),
    ("deny", 0, "stdbuf -oL claude -p x"),
    ("deny", 0, "arch -arm64 claude -p x"),
    ("deny", 0, "if false; then :; elif claude -p x; then :; fi"),
    ("deny", 0, "</dev/null claude -p x"),
    ("deny", 0, "xargs claude -p x"),
    ("deny", 0, "eval claude -p x"),
    # other names and runners
    ("deny", 0, "claude.exe -p x"),
    ("deny", 0, "CLAUDE -p x"),
    ("deny", 0, "Claude.exe -p x"),
    ("deny", 0, "npm exec " + PKG + " -- -p x"),
    ("deny", 0, "npm x " + PKG + " -- -p x"),
    ("deny", 0, "bun x " + PKG + " -p x"),
    ("deny", 0, "npx --package=" + PKG + " claude -p x"),
    ("deny", 0, "pnpm --silent dlx " + PKG + " -p x"),
    ("deny", 0, 'npx "' + PKG + '" -p x'),
    # expansions, quoting and escapes
    ("deny", 0, "$(which claude) -p x"),
    ("deny", 0, '"$(command -v claude)" -p x'),
    ('deny', 0, 'echo "$(claude -p x)"'),
    ("deny", 0, "echo `claude -p x`"),
    ("deny", 0, "C=claude; $C -p x"),
    ("deny", 0, "=claude -p x"),
    ("deny", 0, '"claude" -p x'),
    ("deny", 0, "'claude' -p x"),
    ("deny", 0, "\\claude -p x"),
    ("deny", 0, "c''laude -p x"),
    ("deny", 0, "{ claude -p x; }"),
    # heredoc strip: no delimiter inside quotes, comments or arithmetic; a body
    # without its terminator is checked
    ("deny", 0, 'echo "<<X"\nclaude -p x'),
    ("deny", 0, "echo '<<X'\nclaude -p x\nX"),
    ("deny", 0, "echo 'a <<X b'\nclaude -p x\nX"),
    ("deny", 0, 'echo "a <<X b"\nclaude -p x\nX'),
    ("deny", 0, "echo $((1<<2))\nclaude -p x"),
    ("deny", 0, "echo $((1<<X))\nclaude -p x\nX))"),
    ("deny", 0, "((y = 1<<X))\nclaude -p x\nX))"),
    ("deny", 0, "echo $[1<<X]\nclaude -p x\nX]"),
    ("deny", 0, "echo $((1<<X ))\nclaude -p x\nX"),
    ("deny", 0, "((y = 1<<X ))\nclaude -p x\nX"),
    ("deny", 0, "echo $[1<<X ]\nclaude -p x\nX"),
    ("deny", 0, "ls # <<X\nclaude -p x\nX"),
    ("deny", 0, "cat <<< x\nclaude -p x"),
    ("deny", 0, "cat <<EOF\nclaude -p x"),
    ("allow", 0, "cat <<-'E'\"O\"F\n\tclaude -p x\n\tEOF\nls"),
    ("allow", 0, "cat <<A <<B\nclaude\nA\nclaude\nB\nls"),
    ("allow", 0, "x=$(cat <<EOF\nclaude -p x\nEOF\n)"),
    # rr-hf-r2-triage-1: $'..' is a quote that \' does not close; no heredoc in ${..};
    # a # starts a comment only where bash starts one
    ("deny", 0, "echo $'\\'';claude -p x #'"),
    ("deny", 0, "echo $'\\' <<X ' #'\nclaude -p x\nX"),
    ("deny", 0, "echo ${v#<<X}\nclaude -p x\nX}"),
    ("deny", 0, "echo $(true)#; stdbuf -oL claude -p x"),
    ("deny", 0, "(#don't\nclaude -p x\n)"),
    ("deny", 0, "(true)# <<X\nclaude -p x\nX"),
    ("deny", 0, "(true)#'\nclaude -p x"),
    ("allow", 0, "echo $(true)# <<X\nclaude -p x\nX\nls"),
    ("allow", 0, "echo $'x' <<X\nclaude -p x\nX\nls"),
    ("allow", 0, "ls # it's fine"),
    # rr-hf-r2-triage-1: quoted text is scanned when the program at command
    # position runs it (eval, bash|sh|zsh -c, env -S)
    ("deny", 0, "eval 'claude -p x'"),
    ("deny", 0, "bash -c 'claude -p x'"),
    ("deny", 0, 'sh -c "claude -p x"'),
    ("deny", 0, "zsh -c 'claude -p x'"),
    ("deny", 0, "bash -lc 'claude -p x'"),
    ("deny", 0, "env -S 'claude -p x'"),
    ("deny", 0, "env --split-string='claude -p x'"),
    ("deny", 0, "/usr/bin/env -u X -S 'claude -p x'"),
    ("deny", 0, "env -iS 'claude -p x'"),
    ("deny", 0, "sudo env -S 'claude -p x'"),
    ("allow", 0, 'git -c x=y commit -m "claude"'),
    ("allow", 0, "git commit -S -m 'claude'"),
    ("allow", 0, "env -u X git commit -S -m 'claude'"),
    ("allow", 0, "bash -c 'echo hi'"),
    ("allow", 0, "eval 'ls'"),
]

# rr-hf-r2-triage-1 (3): the fixed form only from the project root.  Rows:
# (expect, cwd, command); CLAUDE_PROJECT_DIR is ROOT, or unset where cwd is
# None (the row then runs from ROOT).
ROWS_CWD = [
    ("allow", ROOT, FIX),
    ("deny", ROOT + "/docs", FIX),
    ("deny", "/tmp", FIX),
    ("deny", None, FIX),
    ("allow", ROOT + "/docs", "claude --version"),
]

ROWS_II = [
    ("allow", 1, "git diff --no-ext-diff --no-textconv %s...HEAD" % B),
    ("allow", 1, "git diff --no-ext-diff --no-textconv --stat %s...HEAD" % B),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --oneline %s..HEAD" % B),
    ("allow", 1, "git show --no-ext-diff --no-textconv --no-show-signature --oneline HEAD:docs/plan-template.md"),
    ("deny", 1, "git diff %s...HEAD" % B),
    ("deny", 1, "git diff --no-ext-diff %s...HEAD" % B),
    ("deny", 1, "ls"),
    ("deny", 1, "cat CLAUDE.md"),
    ("deny", 1, "grep -rn x docs"),
    ("deny", 1, "sed -n 1,5p CLAUDE.md"),
    ("deny", 1, "cd /tmp && git diff --no-ext-diff --no-textconv"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --output=/tmp/x HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --no-index /etc/hosts CLAUDE.md"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --ext-diff HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --textconv HEAD"),
    ("deny", 1, "git -c diff.external=x diff --no-ext-diff --no-textconv"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv -C /tmp"),
    ("deny", 1, "node tools/tracker/tracker.mjs lint"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD; ls"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv $(ls)"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD | head"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv -Oorder HEAD"),
    ("deny", 1, "git  diff --no-ext-diff --no-textconv"),
    ("deny", 1, "/usr/bin/git diff --no-ext-diff --no-textconv"),
    ("allow", 0, "ls"),
    ("allow", 0, "cat CLAUDE.md"),
    ("allow", 0, "git -c x=y log -1"),
    ("allow", 0, "node tools/tracker/tracker.mjs lint"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --outp=/tmp/x HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --output-indicator-new=x HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --ext-d HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --textc HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --no-in /etc/hosts CLAUDE.md"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv `ls`"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv (HEAD)"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD\\\\"),
    ("deny", 1, "GIT_EXTERNAL_DIFF=x git diff --no-ext-diff --no-textconv HEAD"),
    ("deny", 1, "command git diff --no-ext-diff --no-textconv HEAD"),
    ("deny", 1, "git diff --no-textconv --no-ext-diff HEAD"),
    ("deny", 1, "git diff HEAD --no-ext-diff --no-textconv"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --follow x"),
    ("allow", 1, "git diff --no-ext-diff --no-textconv -U3 %s...HEAD -- docs/plan-template.md" % B),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%%H:%%s -n 5 %s..HEAD" % B),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --oneline -n5 --name-status %s..HEAD" % B),
    ("allow", 1, "git show --no-ext-diff --no-textconv --no-show-signature --oneline --stat HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --cached"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv --stat"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD~1 -- docs"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD~2 HEAD~1 HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv main...HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv abc12..HEAD"),
    ("deny", 1, "git diff --no-ext-diff --no-textconv HEAD docs/plan-template.md"),
    ("allow", 1, "git diff --no-ext-diff --no-textconv HEAD~1 HEAD"),
    ("allow", 1, "git diff --no-ext-diff --no-textconv 52fba5c..HEAD^2"),
    ("allow", 1, "git diff --no-ext-diff --no-textconv --name-only HEAD~2...HEAD -- docs"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --oneline"),
    ("allow", 1, "git show --no-ext-diff --no-textconv --no-show-signature --format=%H%n%B HEAD"),
    # rr-headless-fixer-build-plan-1 Q3: the signature program
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%GG -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%GS -n 1"),
    ("deny", 1, "git show --no-ext-diff --no-textconv --no-show-signature --format=%H%GK HEAD"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --oneline -n 1"),
    ("deny", 1, "git show --no-ext-diff --no-textconv HEAD"),
    # rr-hf-r1-triage-1: the sign modifiers, a dangling %, and config formats
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%+GG -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%-GK -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=% GS -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%H%"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%H%%G -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=x -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=oneline -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --oneline --format=x -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%H --oneline -n 1"),
    # rr-hf-r3-triage-1: a closed placeholder list; a modifier, colour, %(..),
    # name, email or anything else is refused
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%-%GG -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%+%GG -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=% %GG -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%-%H -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%C(red)%H -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%(describe) -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%Cred%H -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%an -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%aN -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%x47 -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%H -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%h -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%P -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%p -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%s -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%b -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%B -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%ad -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%cd -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=%d -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=x%ny -n 1"),
    ("allow", 1, "git log --no-ext-diff --no-textconv --no-show-signature --format=100%% -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature -n 1"),
    ("deny", 1, "git log --no-ext-diff --no-textconv --no-show-signature -n5 --name-status %s..HEAD" % B),
    ("deny", 1, "git show --no-ext-diff --no-textconv --no-show-signature HEAD"),
    ("deny", 1, "git show --no-ext-diff --no-textconv --no-show-signature --stat HEAD"),
    ("deny", 1, "git show --no-ext-diff --no-textconv --no-show-signature HEAD:docs/plan-template.md"),
    # the fixer runs no claude either
    ("deny", 1, FIX),
]


def _run_row(expect, marker, command, cwd=ROOT):
    os.environ.pop(MARKER, None)
    if marker:
        os.environ[MARKER] = "1"
    try:
        reason = check({"tool_name": "Bash", "cwd": cwd,
                        "tool_input": {"command": command}})
    finally:
        os.environ.pop(MARKER, None)
    got = "deny" if reason else "allow"
    actor = ACTOR_II if marker else ACTOR_I
    named = reason is None or reason.startswith(actor)
    return got == expect and named, got


def _run_main(marker, stdin_text):
    """main() as a process, for the fail-closed input path."""
    env = {k: v for k, v in os.environ.items() if k != MARKER}
    if marker:
        env[MARKER] = "1"
    p = subprocess.run([sys.executable, os.path.abspath(__file__)], input=stdin_text,
                       capture_output=True, text=True, env=env, timeout=30)
    return "deny" if '"permissionDecision": "deny"' in p.stdout else "allow"


def run_tests():
    os.environ["CLAUDE_PROJECT_DIR"] = ROOT
    failures = total = 0
    for table, rows in (("(i)", ROWS_I), ("(ii)", ROWS_II)):
        for n, (expect, marker, command) in enumerate(rows, 1):
            total += 1
            ok, got = _run_row(expect, marker, command)
            failures += not ok
            print("%s %s#%d exp=%s got=%s marker=%d :: %s" % (
                "PASS" if ok else "FAIL", table, n, expect, got, marker,
                command.replace("\n", "\\n")))
    for n, (expect, cwd, command) in enumerate(ROWS_CWD, 1):
        total += 1
        if cwd is None:  # the Codex adapter sets none
            del os.environ["CLAUDE_PROJECT_DIR"]
        ok, got = _run_row(expect, 0, command, cwd or ROOT)
        os.environ["CLAUDE_PROJECT_DIR"] = ROOT
        failures += not ok
        print("%s cwd#%d exp=%s got=%s cwd=%s :: %s" % (
            "PASS" if ok else "FAIL", n, expect, got, cwd, command[:60]))
    for expect, marker, stdin_text, label in (
            ("deny", 1, "not json", "unreadable input, marker set"),
            ("allow", 0, "not json", "unreadable input, marker unset"),
            ("deny", 1, json.dumps({"tool_name": "Bash", "tool_input": {"command": 7}}),
             "non-string command, marker set")):
        total += 1
        got = _run_main(marker, stdin_text)
        ok = got == expect
        failures += not ok
        print("%s main exp=%s got=%s marker=%d :: %s" % (
            "PASS" if ok else "FAIL", expect, got, marker, label))
    print("%d/%d rows pass" % (total - failures, total))
    return 1 if failures else 0


if __name__ == "__main__":
    if "--test" in sys.argv[1:]:
        sys.exit(run_tests())
    sys.exit(main(sys.argv))
