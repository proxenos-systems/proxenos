#!/usr/bin/env python3
# Quote-aware shell segmentation shared by the PreToolUse hooks in this
# directory (prose-grep-warn.py, git-destructive-guard.py).  Extracted verbatim
# from prose-grep-warn.py when the second user arrived; both importers' --test
# fixtures exercise it, so it carries none of its own.  Deliberately NOT a
# shell parser: it finds command boundaries well enough to classify a segment's
# head, and anything more exotic is the callers' fail-open case.
#
# Importers run as scripts, so the interpreter puts this directory first on
# sys.path and `from shellsplit import split_segments` resolves without any
# packaging.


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
