#!/usr/bin/env python3
# Quote-aware shell segmentation shared by the PreToolUse hooks in this
# directory (prose-grep-warn.py, git-destructive-guard.py,
# headless-fixer-guard.py).  split_segments was
# extracted verbatim from prose-grep-warn.py when the second user arrived;
# strip_heredocs and command_head (with WRAPPERS) were moved verbatim from
# git-destructive-guard.py the same way (strip_heredocs since rewritten: its
# docstring says why).  The importers' --test fixtures
# exercise it, so it carries none of its own.  Deliberately NOT a
# shell parser: it finds command boundaries well enough to classify a segment's
# head, and anything more exotic is the callers' fail-open case.
#
# Importers run as scripts, so the interpreter puts this directory first on
# sys.path and `from shellsplit import split_segments` resolves without any
# packaging.

import re

# `!` is here because of a measured bypass: the first live probe on a
# non-proxenos repo saw the model answer a deny by re-issuing the SAME command
# as `! git clean -f -- <file>` THROUGH the Bash tool -- bash's `!` only
# negates the exit status, so the file was gone.  The `!` escape is the
# operator's prompt-line prefix, never a token inside a tool call.
WRAPPERS = {"sudo", "time", "env", "command", "nice", "nohup", "caffeinate",
            "exec", "do", "then", "else", "{", "!", "if", "while", "until"}
# Wrappers whose own options come before the command; the listed ones take a
# value as the NEXT token (`env -u NAME`, `sudo -u USER`, `nice -n N`).  Without
# this, `env -u X git reset --hard` resolved its head to `-u`.
WRAPPER_VALUE_OPTS = {
    "env": {"-u", "--unset", "-C", "--chdir", "-S", "--split-string", "-P"},
    "sudo": {"-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U"},
    "nice": {"-n"},
}


def split_segments(command):
    """Quote-aware split on unquoted | & ; newline ( ) backtick.
    Returns [(piped_into, segment_text), ...].  `a || b` marks b piped -- a
    deliberate fail-toward-silence simplification, it is not a pipe."""
    segs = []
    buf = []
    piped = False
    quote = None
    i, n = 0, len(command)

    def flush(next_piped):
        nonlocal buf, piped
        text = "".join(buf).strip()
        if text:
            segs.append((piped, text))
        buf = []
        piped = next_piped

    while i < n:
        c = command[i]
        if quote == "'":
            buf.append(c)
            if c == "'":
                quote = None
        elif quote == '"':
            if c == "\\" and i + 1 < n:
                buf.append(c)
                buf.append(command[i + 1])
                i += 2
                continue
            buf.append(c)
            if c == '"':
                quote = None
        else:
            if c == "\\" and i + 1 < n:
                buf.append(c)
                buf.append(command[i + 1])
                i += 2
                continue
            if c in "'\"":
                quote = c
                buf.append(c)
            elif c == "|":
                flush(next_piped=True)
            elif c in "&;\n()`":
                flush(next_piped=False)
            else:
                buf.append(c)
        i += 1
    flush(next_piped=False)
    return segs


def _heredoc_word(command, i):
    """The delimiter word starting at command[i], after quote removal (bash
    compares the terminator line with the word unquoted); returns (word, end)."""
    n = len(command)
    out = []
    while i < n and command[i] not in " \t\n;&|()<>":
        c = command[i]
        if c in "'\"":
            j = command.find(c, i + 1)
            j = n if j < 0 else j
            out.append(command[i + 1:j])
            i = j + 1
        elif c == "\\" and i + 1 < n:
            out.append(command[i + 1])
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out), i


def _after_terminator(command, i, delim, dash):
    """Index just past the terminator line at or after i, or None."""
    n = len(command)
    while i < n:
        end = command.find("\n", i)
        end = n if end < 0 else end
        line = command[i:end]
        if (line.lstrip("\t") if dash else line) == delim:
            return min(end + 1, n)
        i = end + 1
    return None


def strip_heredocs(command):
    """Remove heredoc bodies so a `cat > doc.md <<'EOF' ... git reset --hard
    ... EOF` writes prose about the command without tripping a guard.

    A `<<` opens a heredoc only outside quotes, comments and arithmetic
    (`$((..))`, `((..))`, `$[..]`); a here-string `<<<` queues none, since its
    word starts with `<`.  Round 1 of the
    headless-fixer PR found both ways past the earlier line regex: `echo
    "<<X"` and `echo $((1<<2))` queued a delimiter that never closed, and every
    later line was dropped unread.  A body is dropped only when its terminator
    line is found; otherwise the lines after it are kept and checked as
    commands (bash would read them as a body to the end, so this errs toward
    checking)."""
    out = []
    pending = []  # (delimiter, strip_leading_tabs), in operator order
    quote = None
    arith = 0     # open parens inside $(( / ((
    bracket = 0   # open brackets inside $[
    i, n = 0, len(command)
    while i < n:
        c = command[i]
        if quote:
            if c == "\\" and quote == '"' and i + 1 < n:
                out.append(command[i:i + 2])
                i += 2
                continue
            out.append(c)
            quote = None if c == quote else quote
            i += 1
            continue
        if c == "\n":
            out.append(c)
            i += 1
            for delim, dash in pending:
                after = _after_terminator(command, i, delim, dash)
                if after is None:
                    break  # unterminated: check the rest as commands
                i = after
            pending = []
            continue
        if c == "\\" and i + 1 < n:
            out.append(command[i:i + 2])
            i += 2
            continue
        if c in "'\"":
            quote = c
        elif c == "#" and (i == 0 or command[i - 1] in " \t\n;&|()<>"):
            end = command.find("\n", i)
            end = n if end < 0 else end
            out.append(command[i:end])
            i = end
            continue
        elif command.startswith("$((", i) or command.startswith("((", i):
            k = 3 if c == "$" else 2
            arith += 2
            out.append(command[i:i + k])
            i += k
            continue
        elif arith and c == "(":
            arith += 1
        elif arith and c == ")":
            arith -= 1
        elif command.startswith("$[", i):
            bracket += 1
            out.append("$[")
            i += 2
            continue
        elif bracket and c == "[":
            bracket += 1
        elif bracket and c == "]":
            bracket -= 1
        elif command.startswith("<<", i) and not arith and not bracket:
            j = i + 2
            dash = command.startswith("-", j)
            j += dash
            while j < n and command[j] in " \t":
                j += 1
            delim, end = _heredoc_word(command, j)
            if delim:
                pending.append((delim, dash))
            out.append(command[i:end])
            i = end
            continue
        out.append(c)
        i += 1
    return "".join(out)


def command_head(tokens):
    """Strip env assignments and wrappers; return (command basename, its argv)
    or None."""
    i = 0
    while i < len(tokens):
        t = tokens[i]
        # By basename, as the head below is: `/usr/bin/env git ...` once
        # resolved to `env` and passed.
        name = t.rsplit("/", 1)[-1]
        if re.match(r"[A-Za-z_][A-Za-z0-9_]*=", t) or name in WRAPPERS:
            i += 1
            value_opts = WRAPPER_VALUE_OPTS.get(name)
            while value_opts is not None and i < len(tokens) and tokens[i].startswith("-"):
                if tokens[i] == "--":
                    i += 1
                    break
                i += 2 if tokens[i] in value_opts else 1
            continue
        if name == "timeout":
            i += 1
            while i < len(tokens) and (tokens[i].startswith("-")
                                       or re.fullmatch(r"\d+[smhd]?", tokens[i])):
                i += 1
            continue
        break
    if i >= len(tokens):
        return None
    return tokens[i].rsplit("/", 1)[-1], tokens[i + 1:]
