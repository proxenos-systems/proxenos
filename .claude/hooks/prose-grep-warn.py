#!/usr/bin/env python3
# Warn -- never block -- when a wrap-blind literal-phrase search targets this
# repo's hard-wrapped prose.  PreToolUse hook, wired in .claude/settings.json.
#
# WHY THIS EXISTS. This repo hard-wraps prose, in docs/ and in source comments
# alike, so a multi-word phrase is usually stored with a newline and a comment
# marker in the middle of it ("three different\n# compilers").  A flat
# `grep 'three different compilers'` finds NOTHING there and reads as "already
# clean everywhere" -- the failure is silent and it points the wrong way.  That
# exact miss shipped a stale claim in PR #252; the reviewer caught it, not the
# sweep.  scripts/prose-grep.sh is the wrap-tolerant sweep instrument, but a
# script only helps when remembered: session-history mining found it had never
# been invoked spontaneously since it shipped.  This hook is the mechanical
# reminder -- it inspects each Grep/Bash tool call and, when a multi-word
# literal phrase is searched against wrapped-prose targets, injects a warning
# (hookSpecificOutput.additionalContext) pointing at scripts/prose-grep.sh.
# It NEVER blocks, rewrites, or delays the search.
#
# TRIGGER RULE (tuned against 27,793 real grep/rg invocations from 1,529
# sessions of this repo's history; fire-rate table in the introducing PR):
#   * only non-piped grep/egrep/fgrep/zgrep/ggrep/rg / `git grep` segments --
#     `cmd | grep ...` reads command output, not wrapped files;
#   * the pattern must look like a literal phrase: >= 2 words, no alternation
#     `|`, no `^`/`$` anchors (those are structural greps: headings, TOML
#     keys), and the call must not already be multiline-aware (rg -U, grep -z);
#   * prose targets (docs/, *.md, *.toml, *.txt, README*, or a bare-`.` sweep)
#     always warn; lock/log/tmp/task-output targets never do; code-only
#     targets warn only for a "strong prose" pattern (>= 3 natural-language
#     words not led by a Rust/shell keyword) -- .rs doc comments wrap too, but
#     identifier searches dominate code greps and must stay silent;
#   * anything unparseable fails OPEN (exit 0, no output): a missing warning
#     is today's baseline; a wrong block would be worse than the disease.
#
# Self-test: python3 .claude/hooks/prose-grep-warn.py --test

import json
import re
import shlex
import sys

SEARCH_HEADS = {"grep", "egrep", "fgrep", "zgrep", "ggrep", "rg"}
# Tokens stripped before the head: env assignments are handled separately;
# these are wrappers / shell-keywords a search can legitimately sit behind.
SKIP_TOKENS = {"sudo", "time", "env", "command", "nice", "nohup", "caffeinate",
               "do", "then", "else", "{"}
# Flags that consume the NEXT token as their value (separate-argument form;
# --flag=value and -A3 attach the value and need no lookahead).
VALUE_FLAGS = {"-e", "-f", "-m", "-A", "-B", "-C", "-D", "-d", "-g", "-t", "-T",
               "-j", "-M", "--include", "--exclude", "--exclude-dir", "--label",
               "--type", "--type-not", "--glob", "--iglob", "--regexp", "--file",
               "--max-count", "--context", "--after-context", "--before-context",
               "--threads", "--color", "--colors", "--max-depth", "--max-filesize"}
PATTERN_FLAGS = {"-e", "--regexp"}
GLOB_FLAGS = {"-g", "--glob", "--iglob", "--include", "-t", "--type"}
MULTILINE_FLAGS = {"-U", "--multiline", "--multiline-dotall", "-z", "--null-data"}
RECURSIVE_FLAGS = {"-r", "-R", "--recursive", "--dereference-recursive"}
KEYWORDS = {"fn", "pub", "struct", "enum", "impl", "mod", "use", "let", "const",
            "static", "trait", "type", "async", "match", "if", "for", "while",
            "return", "cargo", "git", "echo", "export"}
PROSE_TYPES = {"md", "markdown", "toml", "txt"}
PROSE_CHARSET = re.compile(r"[A-Za-z0-9 '&,.:;!?-]+\Z")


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


def head_and_args(tokens):
    """Strip env assignments and wrappers; identify a search head.
    Returns (head, rest) with head in SEARCH_HEADS or 'git grep', else (None, [])."""
    i = 0
    while i < len(tokens):
        t = tokens[i]
        if re.match(r"[A-Za-z_][A-Za-z0-9_]*=", t) or t in SKIP_TOKENS:
            i += 1
            continue
        if t in {"timeout", "xargs"}:
            i += 1
            while i < len(tokens) and (tokens[i].startswith("-")
                                       or re.fullmatch(r"\d+[smhd]?", tokens[i])):
                i += 1
            continue
        break
    if i >= len(tokens):
        return None, []
    head = tokens[i].rsplit("/", 1)[-1]
    rest = tokens[i + 1:]
    if head == "git" and rest and rest[0] == "grep":
        return "git grep", rest[1:]
    if head in SEARCH_HEADS:
        return head, rest
    return None, []


def parse_invocation(args):
    """Split a grep/rg argv tail into (patterns, targets, globs, multiline, recursive)."""
    patterns, targets, globs = [], [], []
    multiline = False
    recursive = False
    after_ddash = False
    i = 0
    while i < len(args):
        t = args[i]
        if not after_ddash and t == "--":
            after_ddash = True
            i += 1
            continue
        if not after_ddash and t.startswith("-") and t != "-":
            if t in MULTILINE_FLAGS:
                multiline = True
            if t in RECURSIVE_FLAGS:
                recursive = True
            elif re.fullmatch(r"-[a-zA-Z]+", t) and ("r" in t[1:] or "R" in t[1:]):
                recursive = True  # bundled, e.g. -rn
            base, eq, val = t.partition("=")
            if eq:
                if base in PATTERN_FLAGS:
                    patterns.append(val)
                elif base in GLOB_FLAGS:
                    globs.append(val)
            elif t in VALUE_FLAGS and i + 1 < len(args):
                if t in PATTERN_FLAGS:
                    patterns.append(args[i + 1])
                elif t in GLOB_FLAGS:
                    globs.append(args[i + 1])
                i += 2
                continue
            i += 1
            continue
        if re.match(r"\d*>>?", t) or t.startswith("<"):
            i += 1
            continue
        if t in {">", ">>", "<"}:
            i += 2
            continue
        if not patterns:
            patterns.append(t)
        else:
            targets.append(t)
        i += 1
    return patterns, targets, globs, multiline, recursive


def classify_target(t):
    tl = t.lower().rstrip("/")
    base = tl.rsplit("/", 1)[-1]
    if (tl.endswith((".lock", ".log", ".output"))
            or "/tmp/" in tl or tl.startswith(("tmp/", "/tmp", "/private/tmp"))):
        return "excluded"
    if tl in {".", "..", ""}:
        return "prose"  # a bare sweep includes docs/
    if tl == "docs" or tl.startswith("docs/") or "/docs/" in tl:
        return "prose"
    if tl.endswith((".md", ".markdown", ".toml", ".txt")):
        return "prose"
    if base.startswith("readme") or base in {"changelog", "license", "contributing"}:
        return "prose"
    return "code"


def classify_glob(g):
    if g.startswith("!"):
        return None  # rg exclusion glob, not a target
    if g in PROSE_TYPES:
        return "prose"  # -t/--type value
    return classify_target(g)


def pattern_eligible(p, multiline):
    if multiline or not p:
        return False
    if "|" in p or "^" in p or "$" in p:
        return False
    # key = value shapes (TOML/INI/YAML-ish assignments) are structural
    # single-line searches, not wrappable prose -- even in *.toml targets.
    if re.match(r"[A-Za-z0-9_.'\"-]+\s*=", p):
        return False
    return len(p.split()) >= 2


def strong_prose(p):
    words = p.split()
    return (len(words) >= 3
            and PROSE_CHARSET.fullmatch(p) is not None
            and words[0].lower() not in KEYWORDS)


def quote_arg(t):
    """Quote only when needed so globs stay shell-expandable in the suggestion."""
    if re.search(r"[\s'\"\\]", t):
        return shlex.quote(t)
    return t


def build_message(phrase, suggest_targets):
    tail = "".join(" " + quote_arg(t) for t in suggest_targets)
    return (
        "HARD-WRAP CHECK: {} is a multi-word literal and this search touches "
        "hard-wrapped prose (docs/, *.md, *.toml, source comments). Line-based "
        "grep/rg misses phrases that wrap across lines -- a newline plus a "
        "comment marker can sit mid-phrase -- so zero or few hits are weak "
        "evidence of absence. For a wrap-tolerant sweep run from the repo "
        "root: scripts/prose-grep.sh {}{}. "
        "(Warning only -- the search runs unchanged.)"
    ).format(shlex.quote(phrase), shlex.quote(phrase), tail)


def decide(head, rest):
    patterns, targets, globs, multiline, recursive = parse_invocation(rest)
    phrase = next((p for p in patterns if pattern_eligible(p, multiline)), None)
    if phrase is None:
        return None
    target_classes = [classify_target(t) for t in targets]
    glob_classes = [c for c in (classify_glob(g) for g in globs) if c]
    effective = [c for c in target_classes + glob_classes if c != "excluded"]
    if not effective:
        if targets or globs:
            return None  # everything named is excluded-class (locks, logs, tmp)
        # No explicit target: rg and `git grep` sweep the tree by default;
        # plain grep does only with -r.  A stdin-reading grep is not our case.
        if head in {"rg", "git grep"} or recursive:
            return build_message(phrase, [])
        return None
    suggest = [t for t, c in zip(targets, target_classes) if c != "excluded"]
    if "prose" in effective:
        return build_message(phrase, suggest)
    if strong_prose(phrase):
        return build_message(phrase, suggest)
    return None


def check_bash(command):
    if not command or not re.search(r"\b(grep|rg)\b", command):
        return None
    for piped, seg in split_segments(command):
        if piped:
            continue
        try:
            tokens = shlex.split(seg)
        except ValueError:
            continue
        if not tokens:
            continue
        head, rest = head_and_args(tokens)
        if head is None:
            continue
        msg = decide(head, rest)
        if msg:
            return msg
    return None


def check_grep_tool(tool_input):
    phrase = tool_input.get("pattern") or ""
    if tool_input.get("multiline") is True:
        return None
    if not pattern_eligible(phrase, False):
        return None
    raw = []
    path = tool_input.get("path")
    glob = tool_input.get("glob")
    ftype = tool_input.get("type")
    if path:
        raw.append(classify_target(path))
    if glob:
        c = classify_glob(glob)
        if c:
            raw.append(c)
    if ftype:
        raw.append("prose" if ftype in PROSE_TYPES else "code")
    if not raw:
        return build_message(phrase, [])  # unscoped = repo-wide, docs included
    effective = [c for c in raw if c != "excluded"]
    if not effective:
        return None
    suggest = [path] if path and classify_target(path) != "excluded" else []
    if "prose" in effective:
        return build_message(phrase, suggest)
    if strong_prose(phrase):
        return build_message(phrase, suggest)
    return None


def check(hook_input):
    tool = hook_input.get("tool_name")
    tool_input = hook_input.get("tool_input") or {}
    if tool == "Bash":
        return check_bash(tool_input.get("command") or "")
    if tool == "Grep":
        return check_grep_tool(tool_input)
    return None


def main():
    try:
        data = json.load(sys.stdin)
        msg = check(data)
    except Exception:
        return 0  # fail OPEN: no warning is the baseline; never break the call
    if msg:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "additionalContext": msg,
        }}))
    return 0


# ---------------------------------------------------------------------------
# Self-test.  Fixture 1 is the VERBATIM call from the PR #252 session whose
# silent miss motivated all of this; the negatives are verbatim corpus false-
# positive classes.  Run: python3 .claude/hooks/prose-grep-warn.py --test

def _bash(cmd):
    return {"tool_name": "Bash", "tool_input": {"command": cmd}}


FIXTURES = [
    ("historical PR#252 miss (must fire)",
     _bash("grep -n 'three different compilers' .github/workflows/*.yml "
           "rust-toolchain.toml docs/*.md docs/build/*.md 2>/dev/null"),
     True, "'three different compilers'"),
    ("prose phrase w/ backtick+underscore into docs (must fire; charset must not veto)",
     _bash('grep -n "spawn_blocking\\` is forbidden" -A 3 docs/architecture/invariants.md'),
     True, "docs/architecture/invariants.md"),
    ("strong prose into code target (comment sweep; must fire)",
     _bash("grep -rn 'the trap that would foreclose' crates/proxenos-grants/src/lib.rs"),
     True, None),
    ("rg two-word prose into docs (must fire)",
     _bash('rg -n "served traffic" docs/architecture/invariants.md'),
     True, None),
    ("git grep default tree sweep (must fire)",
     _bash("git grep -n 'served traffic'"),
     True, None),
    ("rg cwd sweep, no path (must fire)",
     _bash("rg 'weak evidence of absence'"),
     True, None),
    ("--include=*.md over code dir (must fire)",
     _bash("grep -rn 'weak evidence of absence' --include='*.md' crates/"),
     True, None),
    ("chained after && with dot target (must fire)",
     _bash("cd docs && grep -rn 'weak evidence' ."),
     True, None),
    ("code identifier search (silent)",
     _bash('grep -rn "pub struct GrantPlane" crates/'),
     False, None),
    ("two-word code-target search (silent)",
     _bash('grep -n "mod tests" src/lib.rs'),
     False, None),
    ("piped grep (silent)",
     _bash('ps aux | grep -c "[c]argo build"'),
     False, None),
    ("anchored structural grep (silent)",
     _bash("grep -n '^version = \"0.23.0\"' Cargo.toml"),
     False, None),
    ("lock-file target (silent)",
     _bash("grep -c 'foo bar' Cargo.lock"),
     False, None),
    ("TOML key = value shape (silent, even in .toml)",
     _bash("grep -l 'workspace = true' crates/*/Cargo.toml"),
     False, None),
    ("single word, trailing space (silent)",
     _bash("grep -rn 'three ' rust-toolchain.toml"),
     False, None),
    ("already multiline-aware rg -U (silent)",
     _bash("rg -U 'foo bar' docs/"),
     False, None),
    ("alternation pattern (silent)",
     _bash("grep -n 'tag 99\\|GrantObserve' docs/architecture/invariants.md"),
     False, None),
    ("log scrape (silent)",
     _bash("grep -E 'test result: ok' /tmp/m8-app-build.log"),
     False, None),
    ("not a search at all (silent)",
     _bash("cargo build --release"),
     False, None),
    ("Grep tool, unscoped prose phrase (must fire)",
     {"tool_name": "Grep", "tool_input": {"pattern": "three different compilers"}},
     True, None),
    ("Grep tool, code identifier in crates (silent)",
     {"tool_name": "Grep",
      "tool_input": {"pattern": "pub struct GrantPlane", "path": "crates/"}},
     False, None),
    ("Grep tool, multiline already set (silent)",
     {"tool_name": "Grep",
      "tool_input": {"pattern": "three different compilers", "multiline": True}},
     False, None),
    ("missing tool_name (silent, no crash)",
     {"tool_input": {"command": "grep 'a b' docs/x.md"}},
     False, None),
]


def run_tests():
    failures = 0
    for name, hook_input, expect_fire, must_contain in FIXTURES:
        msg = check(hook_input)
        fired = msg is not None
        ok = fired == expect_fire
        if ok and fired:
            # Every emitted warning must be valid hook JSON.
            envelope = json.dumps({"hookSpecificOutput": {
                "hookEventName": "PreToolUse", "additionalContext": msg}})
            parsed = json.loads(envelope)
            ok = (parsed["hookSpecificOutput"]["additionalContext"] == msg
                  and "prose-grep.sh" in msg)
            if ok and must_contain:
                ok = must_contain in msg
        print("{} {}".format("PASS" if ok else "FAIL", name))
        if not ok:
            failures += 1
            print("     fired={} expected fire={}".format(fired, expect_fire))
            if msg:
                print("     msg: {}".format(msg))
    print("{}/{} fixtures pass".format(len(FIXTURES) - failures, len(FIXTURES)))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main())
