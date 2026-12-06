# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# python3 >= 3.9, standard library only.
"""How a git path that git wrote C-quoted is read. scripts/check-disclosure.py and
scripts/check-change-text.py both load this file from beside themselves, so one fix
reaches both; each exits 2, naming this file, when it cannot be loaded."""

ESCAPES = {ord("a"): 7, ord("b"): 8, ord("t"): 9, ord("n"): 10, ord("v"): 11, ord("f"): 12, ord("r"): 13,
           ord('"'): 34, ord("\\"): 92}
OCTAL = b"01234567"


def c_unquote(b):
    """A path git wrote C-quoted ("a\\303\\251") -> its bytes; an unquoted one is returned as is. git writes a byte
    as exactly three octal digits; a backslash before anything else (an 8 or a 9 included) is a one-character
    escape, and a trailing one is kept."""
    if not (len(b) >= 2 and b[:1] == b'"' and b[-1:] == b'"'):
        return b
    body, out, i = b[1:-1], bytearray(), 0
    while i < len(body):
        c, nxt = body[i], body[i + 1:i + 4]
        if c != 92 or i + 1 == len(body):
            out.append(c)
            i += 1
        elif len(nxt) == 3 and all(x in OCTAL for x in nxt) and int(nxt, 8) < 256:
            out.append(int(nxt, 8))
            i += 4
        else:
            out.append(ESCAPES.get(body[i + 1], body[i + 1]))
            i += 2
    return bytes(out)
