#!/usr/bin/env python3
# Quote-aware shell segmentation shared by the PreToolUse hooks in this
# directory (prose-grep-warn.py, git-destructive-guard.py).  split_segments was
# extracted verbatim from prose-grep-warn.py when the second user arrived;
# strip_heredocs and command_head (with WRAPPERS) were moved verbatim from
# git-destructive-guard.py the same way.  The importers' --test fixtures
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
