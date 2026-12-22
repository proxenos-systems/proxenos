#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The Report step of `.github/workflows/claude-code-review.yml`.
#
# WHY A SCRIPT. The step used to be forty lines of inline python plus shell.
# It now also POSTS the findings, and that is the part that must be
# deterministic: of the 22 reviews run on 2026-10-08/09, only 8 posted their
# findings inline, because the built-in /code-review skill posts only when IT
# judges the target "a GitHub PR" and a pinned commit range is not one to it,
# whatever the system prompt says. So the skill's review agent ends in its
# findings as a JSON block and this step posts them — every anchorable one, as
# ONE review (one timeline event per run, not one review per comment).
#
# WHERE IT RUNS FROM. The workflow fetches this file from the repository's
# default branch and runs it from $RUNNER_TEMP with `python3 -I`, never from
# the PR's checkout: the step holds the job token, and nothing the PR supplies
# may execute in it (the same rule the reviewer's tool posture states).
#
# WHAT IT DOES, in order:
#   1. reads the session's record (the CLI's execution file): the final
#      message, the review agent's own last message, the model that ran, the
#      permission denials; when either message holds the review's OAuth token
#      or anything shaped like a GitHub or Anthropic credential the review is
#      WITHHELD — nothing of it is posted, inline or
#      in the status comment, which says so, and the exit is 1 (section 3b);
#      so is a session whose init messages do not all name permission mode
#      `default`, or that has none (section 6);
#   2. certifies coverage BY PROVENANCE — every file `git diff --name-only
#      <base>..<sha>` lists (computed by the workflow, never by the session)
#      was read through one of two channels:
#      - the per-file diffs (section 0): every part of the file's diff Read
#        from `.review-diffs/` in the workspace, each line the Reads returned
#        equal to the line this script recomputes for it. A partial cover, or
#        other content at that path, credits nothing;
#      - its `diff --git` header in the output of a real diff command, or in
#        a Read of the exact file the CLI saved such output to. A header in
#        any other file never counts: a PR can carry fake ones. A compound
#        command (`a && b; c`) is credited only when EVERY segment is a diff
#        command, a header-free read-only form (`git log --oneline`, `git
#        show --stat`) or a bare one-word `echo` (#566 round 1's `git show
#        --stat X && git diff …`); the inline step's old rule, any command
#        that STARTS with a diff, also credited `git diff … && cat
#        planted.patch` and went once the per-file diffs were the channel. A
#        header whose section is a `Binary files … differ` stanza counts only
#        when the file's diff is binary without the PR's .gitattributes (its
#        `-diff` prints that stanza for a text file, content unread). A
#        `cd`/`pushd`/`popd` anywhere in a command, other than a leading
#        `cd <workspace> &&`, stops the credit for that command and every
#        later one until a command starts with that prefix again, because
#        the Bash tool keeps its directory between calls and a PR can commit
#        a bare repository (`fake.git/HEAD`, `objects/`, `refs/` are ordinary
#        files) whose diff prints any header it likes (a `cd` the CLI refused
#        never ran, so it moves nothing: the refusals are the record's
#        `permission_denials`); `git -C` is not credited for the same reason,
#        nor a `gh pr diff` of any PR but this one (another PR, `-R`/`--repo`
#        or a URL prints a diff its author chose; any fork can open one). The
#        leading `cd <workspace> &&` is the habit agents have (#573's own
#        delta review used it), and it puts the shell back where the checkout
#        is;
#   3. reads the findings from the ```json block of the review agent's own
#      last message, never from the final message (section 3): a list it
#      cannot read whole makes the run red, and only an explicit `[]` is "no
#      findings". It bounds and sanitizes each field (`file` too) the way
#      the action's own inline-comment tool does (its sanitizer, ported below — re-diff it at
#      every action-pin bump), plus one rule of ours: no session- or
#      PR-derived text in a comment BODY this step posts (an unread file's
#      NAME included) can contain `<!--`, so none can forge a marker (an
#      inline comment's `path` stays the raw diff path GitHub anchors on; it
#      is never a marker source: the `delta` lookup, threads.sh and yield.sh
#      read markers only from bodies, and an anchoring path is a pinned-diff
#      key, where git C-quotes any control character);
#   4. anchors each finding against the pinned diff: GitHub refuses a review
#      comment on a line outside a hunk, so a finding whose line is not in the
#      new side of `git diff <base>..<sha>` is listed in the status comment
#      instead of failing the whole review;
#   5. posts the anchorable findings as one review (`event: COMMENT`, pinned to
#      the reviewed sha; the review never approves or requests changes), each
#      comment ending in a hidden `<!-- claude-review finding=<run>/<n> -->`
#      marker, so its thread can be addressed by run and finding number;
#   6. writes and posts the status comment: certified (with the marker the
#      next `delta` reads), incomplete (naming the files never read, or why
#      the findings could not be read), or did not complete, bounded below
#      GitHub's comment limit; exits 1 unless certified.
#
# Exit: 0 certified; 1 anything else (the status comment says which).
# Posting needs `gh` authenticated with the job token (GH_TOKEN); the
# credential check reads the OAuth token from REVIEW_OAUTH_TOKEN and drops it
# from the environment before any gh call.
import argparse
import html
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import unicodedata

MARKER_REVIEWED = "<!-- claude-review reviewed={sha} -->"
MARKER_FINDING = "<!-- claude-review finding={run}/{n} -->"
MAX_FINDINGS = 32
# Runaway bounds, not a layout: the skill asks for two or three sentences that
# END in the fix, and the 7 summaries of two Opus reviews ran 303 to 826
# characters (2026-12-22). The 400 of before cut the fix off.
MAX_SUMMARY = 4000
MAX_SCENARIO = 4000
MAX_PROSE = 60000
STRIP_PASSES = 8
# GitHub refuses a comment body over 65536 characters, and then the head has
# no status record at all.
MAX_STATUS = 65000
# One listed finding, its reason aside, so that MAX_FINDINGS of them leave room
# for the head: a longer comment loses its tail, and with it whole findings.
# The longest of 16 real ones ran 1194 characters (2026-12-22).
MAX_LISTED = 1500

# ---------------------------------------------------------------------------
# 0. The per-file diffs: written before the session, recomputed for credit
#
# A step before the session runs this file with --write-diffs (the same
# default-branch copy, never the PR's): one file per changed path of the
# pinned range, in parts small enough that ONE Read returns each whole, plus
# an index. The request names the directory, and coverage credits a Read of
# a part only when it returned every line this script recomputes for it, so
# the writer and the check are one function. The PR controls the checkout:
# whatever it committed at that path is removed first (a symlink unlinked,
# never followed), files are named by index, never by a PR path, no PR path
# is ever passed to git (ONE diff of the range, split at its `diff --git `
# headers: a body line always starts `+`, `-`, ` `, `\` or a header keyword,
# so the split is safe, and a rename keeps its compact form), and the PR's
# .gitattributes is out of the diff: `-diff` would print the header and
# "Binary files … differ" with no content (`--text` would dump real binaries;
# an empty attribute source keeps git's own NUL test).

DIFF_DIR = ".review-diffs"
INDEX = "index.txt"
# The Read tool (CLI 2.1.293) returned files of 42 KB (short lines) and 25 KB
# (dense base64) whole, and cut 115 KB and 40 KB files short at its token cap
# (52 KB and 22 KB returned): 20 KB parts come back whole. It has no line cap
# (10,002 two-byte lines, whole) and no long-line cut (a 30,001-character line,
# whole). Measured on that CLI only: a pin bump re-checks them, as it re-runs
# probe-permissions.py.
PART_BYTES = 20 * 1024
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
MIN_GIT = (2, 42)  # --attr-source
# Extended header lines: a body line always starts `+`, `-`, ` ` or `\`.
DELETED = re.compile(rb"(?m)^deleted file mode ")
CREATED = re.compile(rb"(?m)^new file mode ")


def git_bytes(workspace, *args):
    return subprocess.run(["git", *args], cwd=workspace or None, capture_output=True, check=True).stdout


def git_error(e):
    """git's own stderr for a failed git call, else the exception's text."""
    err = getattr(e, "stderr", None)
    return err.decode(errors="replace").strip()[-300:] if err else str(e)


def check_git(workspace):
    out = git_bytes(workspace, "version").decode(errors="replace")
    m = re.search(r"(\d+)\.(\d+)", out)
    if not m or (int(m.group(1)), int(m.group(2))) < MIN_GIT:
        raise RuntimeError(f"git {'.'.join(map(str, MIN_GIT))}+ is needed for --attr-source; found {out.strip()!r}")


def split_parts(text):
    """Whole lines, each part at most PART_BYTES (a longer line is a part of
    its own)."""
    parts, cur, size = [], [], 0
    # Lines end at "\n" only, git's line ending (not splitlines()'s \x0c,
    # \u2028 and the rest).
    for line in re.findall(r"[^\n]*\n|[^\n]+\Z", text):
        n = len(line.encode())
        if cur and size + n > PART_BYTES:
            parts.append("".join(cur))
            cur, size = [], 0
        cur.append(line)
        size += n
    if cur or not parts:
        parts.append("".join(cur))
    return parts


def pinned_parts(workspace, base, sha):
    """[(path as `git diff --name-only` shows it, [(file name, text), ...])],
    in the order git lists the paths. One diff, split at its file headers and
    mapped to the path list by order; the order is asserted (each section's
    header names its path), so a mismatch fails closed."""
    rng = f"{base}..{sha}"
    # The header format is pinned in the flags, not left to the host's git
    # config (`diff.noprefix`, `diff.mnemonicPrefix`, `color.ui=always`, and
    # `diff.submodule=log|diff`, which prints a gitlink change as a
    # `Submodule …` stanza with no `diff --git` header).
    # `--ignore-submodules=none`: the PR's own .gitmodules can say `ignore =
    # all`, which would drop a gitlink change from every listing.
    # `--full-index`: an `index <a>..<b>` line's abbreviated width is chosen
    # from the repository's object count, which can change between the write
    # and the check in one job (a later fetch). Abbreviated, a part whose
    # `index` line was written at one width and recomputed at the other
    # differs at that line, so the per-file channel credits no file whose
    # expected `index` line changed (#859's two runs ended "unread: 24" and
    # "unread: 26"; what changed the width there is not established). Not
    # every part holds that line, and the header channel credits on its own.
    flags = ("-c", "core.quotePath=false", f"--attr-source={EMPTY_TREE}", "diff", "--no-ext-diff", "--no-textconv",
             "--no-color", "--full-index", "--src-prefix=a/", "--dst-prefix=b/", "--ignore-submodules=none",
             "--submodule=short")
    # One name per line: core.quotePath=false still C-quotes a name holding a
    # newline, tab, quote or backslash, so "\n" never splits one.
    shown = git_bytes(workspace, *flags, "--name-only", rng).decode(errors="replace").split("\n")[:-1]
    # A type change (file to symlink or gitlink, or back) is the one case where
    # git prints a listed path as two sections: a deletion, then a creation,
    # under the same header. Only that pair is merged, compared as bytes (two
    # non-UTF-8 names can decode to the same header text, and two different
    # paths can share one: `a b/a b/a` renamed to `a`, next to `a b/a`).
    merged = []
    for s in re.split(rb"(?m)^(?=diff --git )", git_bytes(workspace, *flags, rng)):
        if (s and merged and merged[-1].split(b"\n", 1)[0] == s.split(b"\n", 1)[0]
                and DELETED.search(merged[-1]) and CREATED.search(s)):
            merged[-1] += s
        elif s:
            merged.append(s)
    sections = [s.decode(errors="replace") for s in merged]
    if len(shown) != len(sections):
        raise RuntimeError(f"{rng}: {len(shown)} names and {len(sections)} diff sections")
    out = []
    for i, (name, text) in enumerate(zip(shown, sections), 1):
        # git quotes a name the same way in both places: `"odd\tname"` in the
        # list is `"b/odd\tname"` at the end of the header.
        head = text.split("\n", 1)[0]
        tail = f' "b/{name[1:]}' if name.startswith('"') else f" b/{name}"
        if not head.endswith(tail):
            raise RuntimeError(f"{rng}: diff section {i} is not {name!r}: {head[:200]!r}")
        out.append((name, [(f"{i:04d}-{k}.diff", t) for k, t in enumerate(split_parts(text), 1)]))
    return out


def write_diffs(workspace, base, sha):
    check_git(workspace)
    target = os.path.join(workspace, DIFF_DIR)
    try:
        st = os.lstat(target)
    except FileNotFoundError:
        st = None
    if st is not None and stat.S_ISDIR(st.st_mode):
        shutil.rmtree(target)
    elif st is not None:
        os.unlink(target)
    os.mkdir(target)
    files, total, index = 0, 0, []
    for name, parts in pinned_parts(workspace, base, sha):
        for k, (fname, text) in enumerate(parts, 1):
            with open(os.path.join(target, fname), "x", encoding="utf-8", newline="") as f:
                f.write(text)
            files, total = files + 1, total + len(text.encode())
            index.append(f"{fname}\t{name}" + (f"\t(part {k} of {len(parts)})" if len(parts) > 1 else ""))
    with open(os.path.join(target, INDEX), "x", encoding="utf-8") as f:
        f.write("\n".join(index) + "\n")
    print(f"Wrote {files} file(s), {total} bytes, for {base[:7]}..{sha[:7]} to {DIFF_DIR}/")


# ---------------------------------------------------------------------------
# 1. The session's record

def load_messages(path):
    if not path:
        return []
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError):
        return []
    return data if isinstance(data, list) else []


def session_record(messages):
    """(final message text, model that ran, permission denials)."""
    result, model, denials = "", "", []
    for m in messages:
        if not isinstance(m, dict):
            continue
        if m.get("type") == "system" and m.get("subtype") == "init" and not model:
            model = str(m.get("model") or "")
        if m.get("type") == "result":
            result = str(m.get("result") or "")
            denials = m.get("permission_denials") or []
    return result, model, denials


def init_modes(messages):
    """The permission mode each init message names, in order (None where one
    names none)."""
    return [m.get("permissionMode") for m in messages
            if isinstance(m, dict) and m.get("type") == "system" and m.get("subtype") == "init"]


# ---------------------------------------------------------------------------
# 2. Coverage by provenance

SEGMENT_SPLIT = re.compile(r"\s*(?:&&|\|\||;|\||\n)\s*")
# A real diff command, nothing chained inside the segment (no redirection, no
# substitution), never `--no-index` (which diffs arbitrary files).
DIFF_SEGMENT = re.compile(r"^(?:git\s+diff|gh\s+pr\s+diff)\b[^<>`$]*$")
# Read-only forms whose output cannot carry a header at the start of a line:
# a stat or a one-line log never prints file or commit-message content.
BENIGN_SEGMENT = re.compile(r"^git\s+(?:log|show)\b[^<>`$:]*$")
# A directory change anywhere in a command, as a shell word: `builtin cd x`,
# `then cd x`, `true & cd x` and a subshell's `(cd x` too. A false match only
# withholds credit.
CWD_WORD = re.compile(r"(?:^|[\s;&|(){}!`])(?:cd|pushd|popd)(?=$|[\s;&|)}`])")
# One bare word: without whitespace or quoting it cannot print a header.
BARE_ECHO = re.compile(r"^echo(?:\s+[A-Za-z0-9=_.:/-]+)?$")
BENIGN_NEEDS = re.compile(r"(?:^|\s)--(?:stat|oneline|name-only|name-status)\b")
BENIGN_FORBIDS = re.compile(r"(?:^|\s)(?:-p|-u|--patch|--format\S*|--pretty\S*|-L\S*|-c)\b")
HEADER_IN_OUTPUT = re.compile(r"^diff --git a/.+? b/(.+)$", re.M)
READ_LINE = re.compile(r"^\s*(\d+)\t(.*)$")
BINARY_STANZA = re.compile(r"^Binary files .* differ$", re.M)
SAVED_AT = re.compile(r"Full output saved to: (\S+)")
GH_PR_DIFF_ARGS = re.compile(r"\bgh\s+pr\s+diff\b([^\n;&|]*)")


def gh_diff_is_this_pr(command, pr):
    """Every `gh pr diff` in the command names exactly this PR by number, with
    no `-R`/`--repo`. A flag's value counts as a second argument, which only
    withholds credit."""
    for m in GH_PR_DIFF_ARGS.finditer(command):
        args = m.group(1).split()
        if any(a.startswith("-R") or a.startswith("--repo") for a in args):
            return False
        if not pr or [a for a in args if not a.startswith("-")] != [pr]:
            return False
    return True


def command_credits(command, pr=""):
    """True when the headers in a Bash command's output are a real diff's: every
    segment is a diff command, a header-free read-only form or a bare one-word
    echo."""
    if "--no-index" in command or not gh_diff_is_this_pr(command, pr):
        return False
    segments = [s for s in SEGMENT_SPLIT.split(command.strip()) if s]
    if not segments or not any(DIFF_SEGMENT.match(s) for s in segments):
        return False
    for s in segments:
        if DIFF_SEGMENT.match(s) or BARE_ECHO.match(s):
            continue
        if BENIGN_SEGMENT.match(s) and BENIGN_NEEDS.search(s) and not BENIGN_FORBIDS.search(s):
            continue
        return False
    return True


def from_workspace(command, workspace):
    """The rest of `command` when it starts `cd <workspace> &&` (the rest runs
    only if that cd succeeded, so it runs in the checkout), else None."""
    if not workspace:
        return None
    root = workspace.rstrip("/")
    m = re.match(r"\s*cd\s+([\"']?)(\S+?)/?\1\s*&&\s*(.*)\Z", command, re.S)
    return m.group(3) if m and m.group(2) == root else None


def headers_in(text, binary):
    """The files whose header is in a diff's text, less a `Binary files …
    differ` stanza for a file whose diff is not binary without the PR's
    .gitattributes (`binary`: path → whether it is; unknown counts as not)."""
    found, heads = set(), list(HEADER_IN_OUTPUT.finditer(text))
    for i, h in enumerate(heads):
        section = text[h.end():heads[i + 1].start() if i + 1 < len(heads) else len(text)]
        if not BINARY_STANZA.search(section) or binary.get(h.group(1)):
            found.add(h.group(1))
    return found


def read_lines(body, got):
    """Adds a Read result's numbered lines to `got` (line number → texts). The
    Read tool drops a line's trailing CR, so the comparison does too."""
    for line in body.split("\n"):
        m = READ_LINE.match(line)
        if m:
            got.setdefault(int(m.group(1)), set()).add(m.group(2).rstrip("\r"))
    return got


def covers(text, got):
    lines = text.split("\n")
    if text.endswith("\n"):
        lines.pop()
    return all(line.rstrip("\r") in got.get(n, ()) for n, line in enumerate(lines, 1))


def first_mismatch(text, got):
    """The number of the first line of `text` the Reads in `got` did not
    return as written, or 0 when they returned every line (covers' test)."""
    lines = text.split("\n")
    if text.endswith("\n"):
        lines.pop()
    return next((n for n, line in enumerate(lines, 1) if line.rstrip("\r") not in got.get(n, ())), 0)


def credited_headers(messages, workspace="", pr="", parts=None, notes=None):
    """The changed files the session read: by a `diff --git` header a credited
    command printed, walked in order, or by Reads covering every part of the
    file's per-file diff (`parts`, from pinned_parts; None: that channel is
    off and no binary stanza counts). `moved` is set when a call that moves
    the directory is ISSUED (a failed one may have moved before failing: `cd x
    && false`) unless the CLI REFUSED it (it never ran), and cleared only by a
    successful call that starts from the workspace and moves nowhere else.

    `notes`, when a list, gets the run log's diagnostic lines, numbers only
    (no path, no diff text: the log of a public repository's run is public):
    for each file not credited although some part of its per-file diff was
    Read, each Read part not covered with its first mismatching line, and how
    many of its parts were never Read; then how many Reads of the per-file
    diffs there were, how many of the parts they reached (index.txt is not a
    part), and how many files they credited."""
    binary = {name: any(BINARY_STANZA.search(t) for _, t in ps) for name, ps in parts or []}
    seen, saved, uses, moved = set(), set(), {}, False
    reads = []
    # The refusals arrive only in the final `result` event, so they are read
    # before the walk. `is_error` alone is not a refusal: a call that ran and
    # failed may have moved.
    refused = {d.get("tool_use_id") for d in session_record(messages)[2] if isinstance(d, dict)}
    for m in messages:
        msg = m.get("message") if isinstance(m, dict) else None
        blocks = msg.get("content") if isinstance(msg, dict) else None
        for b in blocks if isinstance(blocks, list) else []:
            if not isinstance(b, dict):
                continue
            if b.get("type") == "tool_use":
                uses[b.get("id")] = b
                command = (b.get("input") or {}).get("command") if b.get("name") == "Bash" else None
                if isinstance(command, str) and b.get("id") not in refused:
                    rest = from_workspace(command, workspace)
                    if CWD_WORD.search(command if rest is None else rest):
                        moved = True
                continue
            if b.get("type") != "tool_result":
                continue
            use = uses.get(b.get("tool_use_id")) or {}
            body = b.get("content")
            if isinstance(body, list):
                body = "\n".join(x.get("text", "") for x in body if isinstance(x, dict))
            body, ok = str(body), not b.get("is_error")
            command = (use.get("input") or {}).get("command")
            if use.get("name") == "Read" and ok:
                reads.append(((use.get("input") or {}).get("file_path"), body))
            if use.get("name") != "Bash" or not isinstance(command, str):
                continue
            rest = from_workspace(command, workspace)
            if rest is not None and not CWD_WORD.search(rest):
                credits = command_credits(rest, pr)
                if ok:
                    moved = False
            else:
                credits = not moved and not CWD_WORD.search(command) and command_credits(command, pr)
            if ok and credits:
                seen.update(headers_in(body, binary))
                saved.update(SAVED_AT.findall(body))
    got = {}
    for path, body in reads:
        if path in saved:
            seen.update(headers_in("\n".join(t for _, ts in sorted(read_lines(body, {}).items()) for t in ts), binary))
        if isinstance(path, str) and workspace:
            read_lines(body, got.setdefault(os.path.normpath(os.path.join(workspace, path)), {}))
    diff_dir = os.path.normpath(os.path.join(workspace, DIFF_DIR)) if workspace else None
    by_parts = set()
    for name, ps in parts or []:
        if diff_dir and all(covers(t, got.get(os.path.join(diff_dir, f), {})) for f, t in ps):
            by_parts.add(name)
    seen |= by_parts
    if notes is not None:
        # `f` is this script's own name for a part (NNNN-K.diff), never a PR path.
        for name, ps in (parts or []) if diff_dir else []:
            if name in seen or not any(got.get(os.path.join(diff_dir, f)) for f, _ in ps):
                continue
            unread = 0
            for f, t in ps:
                part = got.get(os.path.join(diff_dir, f))
                if not part:
                    # Counted, not listed: a never-Read part fails at line 1,
                    # and one line each would flood the log for a big file.
                    unread += 1
                    continue
                n = first_mismatch(t, part)
                if n:
                    notes.append(f"part {f.removesuffix('.diff')}: first mismatching line {n}")
            if unread:
                notes.append(f"file {ps[0][0].partition('-')[0]}: {unread} of {len(ps)} parts never Read")
        read_paths = (os.path.normpath(os.path.join(workspace, path)) for path, _ in reads
                      if diff_dir and isinstance(path, str))
        in_dir = [p for p in read_paths if os.path.dirname(p) == diff_dir]
        # D: the parts whose Reads returned lines, the test F5's count uses
        # (index.txt is not a part); P: every part.
        part_files = [f for _, ps in parts or [] for f, _ in ps]
        reached = sum(1 for f in part_files if diff_dir and got.get(os.path.join(diff_dir, f)))
        notes.append(f"{len(in_dir)} Reads of {DIFF_DIR} seen ({reached} of {len(part_files)} parts), "
                     f"{len(by_parts)} files credited by them")
    return seen


# ---------------------------------------------------------------------------
# 3. Findings, bounded and sanitized
#
# /code-review runs in an agent the CLI forks, and that agent's last message
# ends in the skill's findings: a ```json array, `[]` when there are none. The
# final message does not hold it: at CLI 2.1.345 the CLI rewrites the array as
# a numbered list there, which nothing here reads. The workflow's
# --forward-subagent-text puts the agent's own messages into the record. Each
# thing this rests on is the CLI's and can move with the action pin, so
# whatever is missing makes the run red, never "0 findings".

JSON_BLOCK = re.compile(r"```json\s*\n(.*?)\n```", re.S)
# The parent id of every message of the forked agent; an agent that one starts
# has an id of its own. FORK_TASK is how the record announces the fork.
FORK = "forked-command-code-review"
FORK_TASK = "/code-review"
SEVERITIES = ("important", "pre_existing", "nit")


def agent_message(messages):
    """(text, problem): the review agent's LAST message, and why it is not one
    to read findings from (None when it is). An earlier message never counts:
    its list may be an interim one."""
    messages = [m for m in messages if isinstance(m, dict)]
    forks = sum(m.get("subtype") == "task_started" and m.get("description") == FORK_TASK for m in messages)
    # An event without a message object counts as one that says nothing: were it
    # skipped, an earlier message would stand in for it.
    said = [m["message"] if isinstance(m.get("message"), dict) else {} for m in messages
            if m.get("type") == "assistant" and m.get("parent_tool_use_id") == FORK]
    if not said:
        return "", "the session's record holds no message of the review agent"
    # One message arrives as several events with one id (its thinking, its text).
    last = [m for m in said if m is said[-1] or (m.get("id") and m.get("id") == said[-1].get("id"))]
    blocks = [b for m in last for b in (m.get("content") if isinstance(m.get("content"), list) else [])
              if isinstance(b, dict)]
    text = "".join(str(b.get("text") or "") for b in blocks if b.get("type") == "text")
    if forks != 1:
        return text, f"the session's record names {forks} review agents, not one"
    if not text.strip() or any(b.get("type") == "tool_use" for b in blocks):
        return text, "the record's last message of the review agent holds a tool call or no text, so it is no final message"
    return text, None


def whole_entry(x):
    return (isinstance(x, dict)
            and all(isinstance(x.get(k), str) and x[k].strip() for k in ("file", "summary", "failure_scenario"))
            and type(x.get("line")) is int and x.get("severity") in SEVERITIES)


def normalize_path(p, workspace=""):
    p = p.strip().replace("\\", "/")
    # The skill asks for a repository path; a session can write the checkout's.
    for root in (workspace, os.path.realpath(workspace)) if workspace else ():
        if p.startswith(root.rstrip("/") + "/"):
            p = p[len(root.rstrip("/")) + 1:]
            break
    while p.startswith("./"):
        p = p[2:]
    return p


def read_findings(text, workspace=""):
    """(findings, how many the list holds, problem): the ONE ```json block of
    the review agent's last message, normalized. All or nothing: one entry that
    is not whole makes the list unreadable, and so does any other code fence:
    it may be the real list, cut or not labelled, beside an interim `[]`. A
    second list with no fence at all is not seen."""
    blocks = JSON_BLOCK.findall(text)
    if not blocks:
        return [], 0, "the review agent's last message holds no JSON block"
    rest = JSON_BLOCK.sub("", text, count=1)
    if "```" in rest or "~~~" in rest:
        return [], 0, "the review agent's last message holds another code fence beside its JSON block"
    try:
        data = json.loads(blocks[0])
    except ValueError:
        return [], 0, "the review agent's JSON block does not parse"
    if not isinstance(data, list):
        return [], 0, "the review agent's JSON block is not a list"
    for n, x in enumerate(data, 1):
        if not whole_entry(x):
            return [], 0, f"entry {n} of the review agent's {len(data)} findings is damaged"
    return [{
        # Raw, so a real path anchors as the diff spells it; every place it is
        # SHOWN sanitizes it (render_status).
        "file": normalize_path(x["file"], workspace),
        "line": x["line"],
        "severity": x["severity"],
        "summary": sanitize(x["summary"])[:MAX_SUMMARY],
        "failure_scenario": sanitize(x["failure_scenario"])[:MAX_SCENARIO],
    } for x in data[:MAX_FINDINGS]], len(data), None


# The action's sanitizer (anthropics/claude-code-action
# src/github/utils/sanitizer.ts at the pinned sha), ported function by
# function: `sanitizeContent` then `redactSecrets`, as its inline-comment tool
# applies them, with two additions marked below (the comment strip runs to a
# fixed point; a surviving `<!--` is escaped). Re-diff against upstream at
# every action-pin bump.

def strip_html_comments(s):
    # Upstream strips once; here a stripped body can carry authority (the
    # `reviewed=` marker the next `delta` starts from), so strip again while
    # anything changes: one pass turns `<!<!---->-- … --<!---->>` into a live
    # comment. Bounded, because each level of nesting costs a pass over the
    # whole text; whatever is still nested after the last pass is escaped by
    # defang_comment_openers, so the bound costs only tidiness.
    for _ in range(STRIP_PASSES):
        out = re.sub(r"<!--[\s\S]*?-->", "", s)
        if out == s:
            break
        s = out
    return s


def strip_invisible_characters(s):
    s = re.sub("[\u200B\u200C\u200D\uFEFF]", "", s)
    s = re.sub("[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]", "", s)
    s = s.replace("\u00AD", "")
    return re.sub("[\u202A-\u202E\u2066-\u2069]", "", s)


def strip_markdown_image_alt_text(s):
    s = re.sub(r"!\[[^\]]*\]\(", "![](", s)
    return re.sub(r"!\[[^\]]*\](\[[^\]]*\])", r"![]\1", s)


def strip_markdown_link_titles(s):
    s = re.sub(r"(\[[^\]]*\]\([^)]+)\s+\"[^\"]*\"", r"\1", s)
    return re.sub(r"(\[[^\]]*\]\([^)]+)\s+'[^']*'", r"\1", s)


def strip_hidden_attributes(s):
    for attr in ("alt", "title", "aria-label", r"data-[a-zA-Z0-9-]+", "placeholder"):
        s = re.sub(r"\s" + attr + r"\s*=\s*\"[^\"]*\"", "", s, flags=re.I)
        s = re.sub(r"\s" + attr + r"\s*=\s*'[^']*'", "", s, flags=re.I)
        s = re.sub(r"\s" + attr + r"\s*=\s*[^\s>]+", "", s, flags=re.I)
    return s


def normalize_html_entities(s):
    def printable(n):
        return chr(n) if 32 <= n <= 126 else ""
    s = re.sub(r"&#(\d+);", lambda m: printable(int(m.group(1))), s)
    return re.sub(r"&#x([0-9a-fA-F]+);", lambda m: printable(int(m.group(1), 16)), s)


def redact_github_tokens(s):
    s = re.sub(r"gh[opusr]_[A-Za-z0-9]{36}\b", "[REDACTED_GITHUB_TOKEN]", s)
    return re.sub(r"github_pat_[A-Za-z0-9_]{11,221}\b", "[REDACTED_GITHUB_TOKEN]", s)


def redact_secrets(s):
    s = redact_github_tokens(s)
    s = re.sub(r"sk-ant-[A-Za-z0-9_-]{20,}", "[REDACTED_ANTHROPIC_KEY]", s)
    # Upstream uses variable-width look-behinds (a JSON escape or an ANSI colour
    # code as a boundary); Python's `re` cannot, so the boundary is captured and
    # kept instead — the same strings match.
    s = re.sub(r"(\b|\\(?:[nrtbf\"\\/]|u[0-9a-fA-F]{4})|\[[0-9;]*m)((?:AKIA|ASIA)[A-Z0-9]{16})\b",
               r"\1[REDACTED_AWS_KEY_ID]", s)
    s = re.sub(r"xox[abpsr]-[A-Za-z0-9-]{10,}", "[REDACTED_SLACK_TOKEN]", s)
    return re.sub(r"eyJ[A-Za-z0-9_-]{10,2000}\.eyJ[A-Za-z0-9_-]{10,4000}\.[A-Za-z0-9_-]{10,2000}\b",
                  "[REDACTED_JWT]", s)


def defang_comment_openers(s):
    """Not upstream's. Whatever the session wrote, an opener that survives the
    strip (unclosed, or rebuilt from `&#60;!--` by the entity step) is escaped,
    so no session-derived text in a comment this step posts can contain
    `<!--` — and so none can carry a `claude-review` marker."""
    return s.replace("<!--", "&lt;!--")


def unwrap(s):
    """The sanitizer's steps before redaction: the text with hidden comments,
    invisible characters, markdown titles and hidden attributes gone and
    entities decoded."""
    s = strip_html_comments(s)
    s = strip_invisible_characters(s)
    s = strip_markdown_image_alt_text(s)
    s = strip_markdown_link_titles(s)
    s = strip_hidden_attributes(s)
    return normalize_html_entities(s)


def sanitize(s):
    s = redact_github_tokens(unwrap(s))
    return defang_comment_openers(redact_secrets(s))


# ---------------------------------------------------------------------------
# 3b. A credential in what the session wrote withholds the review
#
# The session's context can hold more than the workspace: an instruction
# file's `@path` imports load at startup, outside the Read scope and past the
# `.git/` deny. The workflow's "Pin the agent instructions" step removes every
# instruction file the PR supplies; that is the control, and this is only the
# backstop behind it. An injection that reached a secret would ask for it in
# the final message or in a finding, both of which this step posts, so a final
# message, or a last message of the review agent, holding the
# review's OAuth token (the workflow passes it as REVIEW_OAUTH_TOKEN, for this
# comparison only), the job token (GH_TOKEN, the one in .git/config) or
# anything shaped like a GitHub or Anthropic credential posts nothing but a
# "withheld" status, and the step fails. Redaction alone is not enough: the
# sanitizer needs 36 characters after `ghp_` and 20 after `sk-ant-`, so a cut
# token passes it.
#
# Checked as written; after the sanitizer's unwrapping (a comment, an
# invisible character or an entity splitting the token); in every string a
# ```json block decodes to (`\u0073k-ant-…`); and as GitHub renders it (a
# markdown backslash escape, an empty HTML tag, or an emphasis or code-span
# mark splitting it: `sk\-ant-`, `sk<i></i>-ant-`, `s*k*-ant-`, `sk-_ant_-`;
# over-approximated on purpose, see rendered()). Each token
# is matched by any 24 of its letters and digits in a row, punctuation and
# whitespace dropped, so a fragment (its `sk-ant-oat01-` or `ghs_` prefix cut,
# or spaced) is found too; a token shorter than that is not compared at all
# (a placeholder like `GH_TOKEN=test` would match ordinary prose), and one
# chunked shorter or encoded passes. A shape needs a body after its prefix
# (`sk-ant-` and `github_pat_` with 8 or more token characters), so a review
# that names a prefix, as reviews of this repository's credential code do,
# is posted; one that quotes a fixture token from the diff is withheld: the
# status says so, and the run log holds the text while the repository is
# private.

CREDENTIAL = re.compile(r"gh[opsur]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{8,}|sk-ant-[A-Za-z0-9_-]{8,}")


def json_strings(v):
    if isinstance(v, str):
        yield v
    elif isinstance(v, list):
        for x in v:
            yield from json_strings(x)
    elif isinstance(v, dict):
        for k, x in v.items():
            yield k
            yield from json_strings(x)


TOKEN_WINDOW = 24


def alnum(s):
    return re.sub(r"[^A-Za-z0-9]", "", s)


# A link's destination, a reference label and a definition line are not
# shown: GitHub shows only the link text, so adjacent links read as one run.
# A destination may hold balanced parentheses, one level deep: `](a(b))`.
LINK_DEST = re.compile(r"\]\((?:[^()]|\([^()]*\))*\)|\]\[[^\]]*\]")
LINK_DEF = re.compile(r"(?m)^ {0,3}\[[^\]]+\]:.*$")
# A character reference GitHub decodes: only one that ends in `;`. It shows
# `&#53`, `&lt` and `&copy` as written (html.unescape would decode them, and
# eat letters and digits GitHub shows).
ENTITY = re.compile(r"&(?:#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[A-Za-z][A-Za-z0-9]{1,31});")
# U+034F (combining grapheme joiner) and the variation selectors are Mn, not
# Cf, but show nothing either.
INVISIBLE_EXTRA = ({"\u034f", "\u180b", "\u180c", "\u180d", "\u180f"}
                   | {chr(c) for c in range(0xFE00, 0xFE10)} | {chr(c) for c in range(0xE0100, 0xE01F0)})


def rendered(s, links=True):
    """An over-approximation of what GitHub shows of `s`: backslash escapes
    and HTML tags gone; every `*`, `` ` `` and `~` gone, paired as emphasis
    or not; link destinations, reference labels, definition lines and every
    `[` and `]` gone; then every `;`-terminated character reference decoded,
    named ones included (`&ZeroWidthSpace;`; GitHub shows an unterminated one
    as written), and every invisible format character (Unicode Cf,
    U+034F and the variation selectors) gone. With `links` false the link
    syntax is kept: a `][label]` with no definition, a `](…)` with no `[`
    and a definition-shaped line inside a paragraph are shown, so
    holds_credential reads both views. Only the check reads this text, never
    a post, so decoding here cannot undo the sanitizer's `<!--` escape.

    It over-strips on purpose: a glob's lone `*` goes too, so a review that
    writes `` `sk-ant-oat*`-prefixed `` reads as the shape
    `sk-ant-oat-prefixed` and is withheld. That false withhold fails safe, and
    is accepted (operator, 2026-10-28) until a follow-up renders with GitHub's
    own renderer; pairing delimiters by hand let `**s*k***-ant-…`, which
    GitHub shows as a contiguous `sk-ant-…`, through. `_` is handled in two
    more views (holds_credential), never here: `github_pat_` needs its own
    underscores."""
    s = re.sub(r"[*`~]", "", re.sub(r"<[^>]*>", "", s.replace("\\", "")))
    if links:
        s = LINK_DEST.sub("", LINK_DEF.sub("", s)).replace("[", "").replace("]", "")
    s = ENTITY.sub(lambda m: html.unescape(m.group(0)), s)
    return "".join(c for c in s if unicodedata.category(c) != "Cf" and c not in INVISIBLE_EXTRA)


def holds_credential(result, *tokens):
    """True when `result` holds a credential shape or a TOKEN_WINDOW-long run
    of any of `tokens`' letters and digits (the OAuth token, the job token)."""
    texts = [result]
    for m in JSON_BLOCK.finditer(result):
        try:
            texts += json_strings(json.loads(m.group(1)))
        except ValueError:
            continue
    pieces = set()
    for token in tokens:
        body = alnum(token or "")
        if len(body) >= TOKEN_WINDOW:
            pieces |= {body[i:i + TOKEN_WINDOW] for i in range(len(body) - TOKEN_WINDOW + 1)}
    for t in texts:
        u = unwrap(t)
        # The `_`-stripped view catches `_` emphasis splitting a shape
        # (`sk-_ant_-…` shows `sk-ant-…`); the `*`-only view keeps a
        # `github_pat_` token that `*` also split; the `_`-collapsed view
        # catches emphasis on a prefix split at the token's own `_`
        # (`_ghp_\_…` shows `ghp_…`, which the `*`-only view reads `ghp__`).
        views = [t, u]
        for r in (rendered(u), rendered(u, links=False)):
            views += [r, r.replace("_", ""), re.sub(r"_+", "_", r)]
        if any(CREDENTIAL.search(v) for v in views):
            return True
        # The window reads letters and digits only, so the `_` views add
        # nothing to it: one scan per distinct squashed text.
        if any(p in squashed for squashed in {alnum(v) for v in views} for p in pieces):
            return True
    return False


# ---------------------------------------------------------------------------
# 4. Anchors: the new-side lines the pinned diff covers

HUNK = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@")


def parse_hunks(diff_text):
    """{path: set of new-side line numbers inside a hunk (context + added)}.
    A deleted file has no new side; a binary file has no hunks. A `+++ ` line
    is a header only before the file's first hunk (inside one it is an added
    line that starts `++ `), and git ends it with a TAB when the name has a
    space."""
    hunks, path, line = {}, None, None
    # "\n" only: splitlines() also cuts at a form feed or U+2028 inside an
    # added line, and every later line of the hunk would shift.
    for raw in diff_text.removesuffix("\n").split("\n"):
        if raw.startswith("diff --git "):
            path, line = None, None
        elif raw.startswith("+++ ") and line is None:
            target = raw[4:].rstrip("\t")
            path = None if target == "/dev/null" else (target[2:] if target.startswith("b/") else target)
            if path is not None:
                hunks.setdefault(path, set())
            line = None
        elif raw.startswith("@@ "):
            m = HUNK.match(raw)
            line = int(m.group(1)) if m else None
        elif line is not None and path is not None:
            if raw.startswith("\\"):
                continue
            if raw.startswith("+") or raw.startswith(" ") or raw == "":
                hunks[path].add(line)
                line += 1
    return hunks


def split_anchorable(findings, hunks):
    anchorable, unanchorable = [], []
    for f in findings:
        if f["line"] >= 1 and f["line"] in hunks.get(f["file"], ()):
            anchorable.append(f)
        else:
            unanchorable.append(dict(f, reason="line outside the reviewed diff"))
    return anchorable, unanchorable


# ---------------------------------------------------------------------------
# 5. Posting

def comment_body(f, run_id, n):
    return f"**[{f['severity']}]** {f['summary']}\n\n{f['failure_scenario']}\n\n" + MARKER_FINDING.format(run=run_id, n=n)


def review_payload(findings, sha, run_id, what):
    return {
        "commit_id": sha,
        "event": "COMMENT",
        "body": f"**Claude review** of {what}: {len(findings)} inline finding(s); the status comment carries the summary.",
        "comments": [
            {"path": f["file"], "line": f["line"], "side": "RIGHT", "body": comment_body(f, run_id, n)}
            for n, f in enumerate(findings, 1)
        ],
    }


def gh(args, stdin=None):
    p = subprocess.run(["gh", *args], input=stdin, capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def post_findings(findings, repo, pr, sha, run_id, what, run=gh):
    """Post as one review. On a 422 (GitHub refused an anchor) fall back to
    one comment per finding, so a single bad anchor cannot take the others
    down; any other failure (rate limit, 5xx, a timeout after the review was
    created) posts nothing more, so nothing is posted twice. Returns
    (posted, failed)."""
    if not findings:
        return [], []
    payload = review_payload(findings, sha, run_id, what)
    code, _, err = run(["api", "-X", "POST", f"repos/{repo}/pulls/{pr}/reviews", "--input", "-"], json.dumps(payload))
    if code == 0:
        return list(findings), []
    if "HTTP 422" not in err:
        print(f"::warning::The review could not be posted: {err.strip()[:300]}")
        return [], [dict(f, reason=f"the review could not be posted ({sanitize(err.strip()[:120])})") for f in findings]
    print(f"::warning::One review refused ({err.strip()[:300]}); posting the findings one by one.")
    posted, failed = [], []
    for n, f in enumerate(findings, 1):
        single = {"commit_id": sha, "path": f["file"], "line": f["line"], "side": "RIGHT",
                  "body": comment_body(f, run_id, n)}
        code, _, err = run(["api", "-X", "POST", f"repos/{repo}/pulls/{pr}/comments", "--input", "-"], json.dumps(single))
        if code == 0:
            posted.append(f)
        else:
            failed.append(dict(f, reason=f"GitHub refused the anchor ({sanitize(err.strip()[:120])})"))
    return posted, failed


# ---------------------------------------------------------------------------
# 6. The status comment

def render_status(*, ok, concluded, has_record, what, total, unseen, sha, kind, fallback, posted, unanchorable,
                  prose, findings, conclusion, uncreditable=frozenset(), withheld=False, wrong_mode=False, modes=(),
                  problem=None, stated=0, damaged=False):
    out = []
    if withheld:
        out += [f"**Claude review withheld** for {what}", "",
                "The session's final message, or its review agent's last message, holds the review's OAuth or job token "
                "or a string shaped like a credential "
                "(`gh*_…`, `github_pat_…`, `sk-ant-…`), so none of it was posted: no findings, no summary, no "
                "coverage certificate. That is what a prompt injection that worked looks like. Before another "
                "`/review`, read the PR's instruction files by hand (`CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` "
                "and `.claude/`, at any depth) and the run. A review that only quoted a credential-shaped string "
                "from the diff is withheld too."]
    elif wrong_mode:
        # The modes are the session record's own text: sanitized like the rest of it.
        seen = ", ".join("none" if m is None else f"`{sanitize(str(m))}`" for m in modes) or "no init message"
        out += [f"**Claude review withheld** for {what}", "",
                f"The session did not run in permission mode `default` (its record shows: {seen}), so none of it "
                "was posted: no findings, no summary, no coverage certificate. In another mode a command no allow "
                "rule covers can run. The mode is read after the session ran, so this catches it, it does not "
                "prevent it: before another `/review`, check the workflow's last `claude_args` flag and the action pin."]
    elif ok:
        out += [f"**Claude review** of {what}", "",
                f"Coverage certified: the session read the diff of all {total} changed file(s)."]
        # Read by the next `/review delta` on this PR; an explicit `<sha>..`
        # review writes no marker (its base may never have been reviewed).
        if kind != "explicit":
            out.append(MARKER_REVIEWED.format(sha=sha))
    elif concluded:
        out += [f"**Claude review incomplete** for {what}", ""]
        if problem:
            out += [f"The findings could not be read: {problem}. None is posted inline, this review certifies nothing "
                    "and a later `/review delta` will not skip these commits. "
                    + ("The session's final message is below: answer the findings it states by number, then ask for "
                       "`/review` again." if prose else "There is no final message to show: ask for `/review` again.")]
        if problem and unseen:
            out.append("")
        if unseen:
            out += [f"The session concluded but never read the diff of {len(unseen)} of {total} changed file(s), "
                    "so this review certifies nothing and a later `/review delta` will not skip these commits:"]
        # A changed file's NAME is the PR's text: sanitized like a finding, so
        # a name holding `<!-- claude-review reviewed=… -->` cannot plant the
        # marker the next `/review delta` starts from.
        out += [f"- `{sanitize(f)}`" + (" (its name is not valid UTF-8, so it can never certify)"
                                        if f in uncreditable else "")
                for f in unseen[:20]]
        if len(unseen) > 20:
            out.append(f"- … and {len(unseen) - 20} more")
    else:
        out += [f"**Claude review did not complete** for {what}", ""]
        if has_record:
            out.append(f"The session ended (conclusion `{conclusion or 'none'}`) without leaving a review. "
                       "Its final message, if it left one, is below; the Claude step's log in the run has any error.")
            if problem:
                out.append(f"The findings could not be read: {problem}.")
        elif damaged:
            out.append("The session's record could not be read, so any findings it held are not shown here. "
                       "The Claude step's log in the run has any error.")
        else:
            out.append("No session record was written: the review never started, or its step was killed before "
                       "writing one. The failing step's log in the run has the error.")
    if fallback:
        out += ["", "`delta` had no certified review on this PR to start from, so this reviewed the whole PR."]
    if stated > MAX_FINDINGS:
        out += ["", f"The session reported {stated} findings; the first {MAX_FINDINGS} are handled here, the rest are "
                    + ("only in its final message below." if prose else
                       "not shown: it left no final message.")]
    if unanchorable:
        out += ["", "Not posted inline (the line is outside the reviewed diff, or posting failed):"]
        for f in unanchorable:
            text = f"- `{sanitize(f['file'])}:{f['line']}` — **[{f['severity']}]** {f['summary']} {f['failure_scenario']}"
            out.append(text[:MAX_LISTED] + (" … (cut)" if len(text) > MAX_LISTED else "") + f" _({f['reason']})_")
    if prose:
        # It can be the only place a finding is shown, so a cut says so.
        shown = sanitize(prose)
        out += ["", shown[:MAX_PROSE]]
        if len(shown) > MAX_PROSE:
            out += ["", "_… cut here: the rest of the session's final message is not shown._"]
    body = "\n".join(out) + "\n"
    details = ""
    if findings:
        details = "\n".join(["", "<details>", f"<summary>Findings as JSON ({len(findings)})</summary>", "", "```json",
                             json.dumps([dict(f, file=sanitize(f["file"])) for f in findings], indent=2,
                                        ensure_ascii=False), "```", "</details>"]) + "\n"
    if len(body) + len(details) <= MAX_STATUS:
        return body + details
    # Too long: the JSON goes first (every finding is listed above it or
    # posted inline), then the tail is cut. The marker sits in the head.
    note = "\n_The findings JSON is omitted: it would take this comment past GitHub's size limit._\n" if findings else ""
    if len(body) + len(note) > MAX_STATUS:
        cut = "\n\n_… cut here: the rest would take this comment past GitHub's size limit._\n"
        body = body[:MAX_STATUS - len(note) - len(cut)] + cut
    return body + note


# ---------------------------------------------------------------------------

def main(argv=None, run=None):
    run = run or gh  # resolved at call time so a test can inject a fake
    # Popped, not read: no gh call this script makes inherits it.
    token = os.environ.pop("REVIEW_OAUTH_TOKEN", "")
    ap = argparse.ArgumentParser(description=__doc__)
    for name in ("exec-file", "expected", "diff", "repo", "pr", "sha", "base", "kind", "model", "effort",
                 "conclusion", "run-url", "run-id", "status-out"):
        ap.add_argument("--" + name, default="")
    # Where the session's shell started: the checkout (the runner sets it).
    ap.add_argument("--workspace", default=os.environ.get("GITHUB_WORKSPACE", ""))
    ap.add_argument("--fallback", default="0")
    ap.add_argument("--post", action="store_true", help="post the review and the status comment (else print them)")
    ap.add_argument("--write-diffs", action="store_true",
                    help=f"before the session: write the per-file diffs to <workspace>/{DIFF_DIR} and exit")
    a = ap.parse_args(argv)
    if a.write_diffs:
        try:
            write_diffs(a.workspace, a.base, a.sha)
        except (OSError, RuntimeError, subprocess.CalledProcessError) as e:
            print(f"::error::Could not write the per-file diffs: {git_error(e)}")
            return 1
        return 0

    messages = load_messages(a.exec_file)
    result, used, _denials = session_record(messages)
    has_record = bool(messages)
    damaged = not has_record and os.path.exists(a.exec_file)
    concluded = a.conclusion == "success"
    # The action's agent mode asks for auto mode, and only the workflow's last
    # claude_args flag keeps the session in default. Every init message must
    # say exactly `default`, and there must be one; an empty or unreadable
    # record is never withheld for its mode.
    modes = init_modes(messages)
    wrong_mode = has_record and not (modes and all(m == "default" for m in modes))

    # "\n" only: core.quotePath=false leaves U+2028, U+0085 and the like
    # unquoted in a path, and splitlines() would cut it in two. It writes a
    # path's non-UTF-8 bytes raw, too: such a name is listed (with U+FFFD) but
    # never credited, since two of them can decode to the same text and a Read
    # of one would credit both.
    expected, uncreditable = [], set()
    try:
        for line in (open(a.expected, "rb").read().split(b"\n") if a.expected else []):
            if not line:
                continue
            try:
                expected.append(line.decode("utf-8"))
            except UnicodeDecodeError:
                expected.append(line.decode("utf-8", errors="replace"))
                uncreditable.add(expected[-1])
    except OSError:
        expected = []
    total = len(expected)
    parts = None
    if a.workspace and a.base and a.sha:
        try:
            parts = pinned_parts(a.workspace, a.base, a.sha)
        except (OSError, RuntimeError, subprocess.CalledProcessError) as e:
            # Fails closed: no per-file diff credits, no binary stanza counts.
            print(f"::warning::Could not recompute the per-file diffs: {git_error(e)}")
    notes = []
    seen = credited_headers(messages, a.workspace, a.pr, parts, notes)
    # The coverage diagnostic goes to the run log only, never into a posted
    # comment: printed at once, so a raise on the posting path cannot lose
    # it, and to stderr, so the dry run's payload still opens stdout.
    for line in notes:
        print(line, file=sys.stderr)
    unseen = [f for f in expected if f not in seen or f in uncreditable]
    for f in sorted(uncreditable):
        print(f"::notice::{sanitize(f)!r}: the name is not valid UTF-8, so this file can never certify.")
    if total == 0:
        unseen = [f"(could not list the changed files of {a.base[:7]}..{a.sha[:7]})"]
    # The job token too: it is the one in .git/config, and an injection can
    # ask for it without its `ghs_` prefix, which the shape check needs.
    agent, problem = agent_message(messages)
    if not has_record:
        problem = "the session's record is empty or cannot be read" if damaged else "the session left no record"
    withheld = any(holds_credential(text, token, os.environ.get("GH_TOKEN", "")) for text in (result, agent))
    findings, stated = [], 0
    if not problem:
        findings, stated, problem = read_findings(agent, a.workspace)
    ok = concluded and not unseen and not withheld and not wrong_mode and not problem

    prose = result.strip()
    if withheld or wrong_mode:
        findings, stated, prose = [], 0, ""
    try:
        # newline="": a lone CR inside an added line stays in its line, as
        # parse_hunks counts lines (universal newlines would add one).
        diff_text = open(a.diff, encoding="utf-8", errors="replace", newline="").read() if a.diff else ""
    except OSError:
        diff_text = ""
    anchorable, unanchorable = split_anchorable(findings, parse_hunks(diff_text))

    if a.kind == "full":
        reviewed = f"`{a.sha[:7]}` (the whole PR, from `{a.base[:7]}`)"
    else:
        reviewed = f"`{a.base[:7]}..{a.sha[:7]}` (the commits since `{a.base[:7]}`)"
    # `used` is the session record's own text: sanitized like the rest of it.
    what_short = f"{reviewed} · `{sanitize(used) or a.model}` · effort `{a.effort}`"

    posted, failed = [], []
    if a.post:
        posted, failed = post_findings(anchorable, a.repo, a.pr, a.sha, a.run_id, what_short, run=run)
    else:
        posted = anchorable
        print(json.dumps(review_payload(anchorable, a.sha, a.run_id, what_short), indent=2))
    unanchorable += failed

    # threads.sh and yield.sh read `<n> inline finding` here. A run whose
    # findings have no thread to answer on carries no such count, so that
    # `close-round` refuses it without --legacy instead of passing it as "0". A
    # record that cannot be read, or that a session which succeeded did not
    # leave, may have held findings: only a session that did not succeed and
    # left no file keeps the "0".
    if has_record and (withheld or wrong_mode):
        found = "findings withheld"
    elif problem and (has_record or damaged or concluded):
        found = "findings not read"
    elif stated > MAX_FINDINGS:
        found = f"{stated} findings reported, inline findings for the first {MAX_FINDINGS} at most"
    elif unanchorable and not posted:
        found = "no inline findings"
    else:
        found = f"{len(posted)} inline finding(s)"
    if unanchorable:
        found += f" · {len(unanchorable)} listed in the summary"
    what = f"{what_short} · {found} · [run]({a.run_url})"

    status = render_status(ok=ok, concluded=concluded, has_record=has_record, what=what, total=total, unseen=unseen,
                           sha=a.sha, kind=a.kind, fallback=a.fallback == "1", posted=posted,
                           unanchorable=unanchorable, prose=prose, findings=findings, conclusion=a.conclusion,
                           uncreditable=uncreditable, withheld=withheld, wrong_mode=wrong_mode, modes=modes,
                           problem=problem, stated=stated, damaged=damaged)
    if a.status_out:
        # A JSON escape can leave half a character (a lone surrogate) in a
        # finding, which UTF-8 cannot hold: a "?" there, not a crash after the
        # findings were posted.
        with open(a.status_out, "w", encoding="utf-8", errors="replace") as f:
            f.write(status)
    if a.post:
        code, _, err = run(["pr", "comment", a.pr, "--repo", a.repo, "--body-file", a.status_out])
        if code != 0:
            print(f"::error::Could not post the status comment: {err.strip()[:300]}")
            return 1
    else:
        print(status)
    if withheld:
        print("::error::Review withheld: a message of the session holds the OAuth token or a credential-shaped string.")
        return 1
    if wrong_mode:
        print("::error::Review withheld: the session's permission mode was not `default`.")
        return 1
    if problem:
        print(f"::error::Review not certified: its findings could not be read ({problem}).")
    if not ok:
        print(f"::error::Review not certified (conclusion='{a.conclusion}'; changed files {total}, unread: {len(unseen)}).")
        return 1
    return 0


def guarded(argv, run=None):
    """A crash here must still leave the per-head record: post a minimal
    'did not complete' status before exiting red."""
    run = run or gh
    try:
        return main(argv, run=run)
    except Exception as e:  # noqa: BLE001 — the record matters more than the cause
        print(f"::error::The Report step failed: {type(e).__name__}: {e}")
        args = list(argv if argv is not None else sys.argv[1:])
        opt = lambda k: args[args.index(k) + 1] if k in args and args.index(k) + 1 < len(args) else ""
        if "--post" in args and opt("--repo") and opt("--pr"):
            body = (f"**Claude review did not complete** for `{opt('--sha')[:7]}` · [run]({opt('--run-url')})\n\n"
                    f"The Report step failed ({type(e).__name__}), so nothing was posted or certified; "
                    "the step's log in the run has the error.\n")
            run(["pr", "comment", opt("--pr"), "--repo", opt("--repo"), "--body", body])
        return 1


if __name__ == "__main__":
    sys.exit(guarded(None))
