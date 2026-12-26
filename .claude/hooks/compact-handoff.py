#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Standing compaction instructions, and the re-read rule after a compaction.
# PreCompact and SessionStart hook, wired in .claude/settings.json; its
# SessionStart group matches `compact|resume`, the two sources it answers, so
# startup and /clear start no interpreter for it.
#
# WHY THIS EXISTS.  A long-lived session (the coordinator, the arbiter, a
# builder) flushes its state to disk and then hands the operator a
# `/compact <instruction>` to paste.  Messages from other sessions arrive
# between the flush and the paste (the coordinator's ledger shows about one
# event a minute in busy hours, 2026-11-17), so the instruction is stale by
# the time it runs.  With this hook the instruction is produced when the
# compaction starts, so the operator queues `/flush-state` and a bare
# `/compact` at any time (`/flushcompact` queues both) and nothing has to be
# written in between.
#
# MEASURED on Claude Code 2.1.327, 2026-11-17, in a scratch project:
#   - queued commands are held to the end of the turn and run in order; no
#     cross-session message was handled between the flush turn and the
#     compaction, and the two that arrived during the compaction were
#     delivered whole to the compacted session;
#   - PreCompact stdout and the user's `/compact <text>` both reach the
#     summary (a marker token from each appeared in it);
#   - SessionStart `compact` additionalContext reaches the next turn;
#   - after `/model sonnet` the compaction request went to that model.
# A summary also carried the flush skill's own instruction forward as a "next
# step", and the compacted session went on filing later messages as flush
# entries: hence item 5 of the PreCompact text and item 3 of the one after.
#
# OUTPUT.
#   PreCompact (manual or auto): the instruction below, as plain stdout.
#   SessionStart, source `compact`: additionalContext, the re-read rule.
#   SessionStart, source `resume`, when the input says the prompt cache has
#     likely expired and the context is at least COLD_FLOOR_TOKENS: a one-line
#     systemMessage for the operator with the cheaper way to compact.
#   Anything else: nothing.
# FAIL OPEN: any error prints nothing and exits 0.
#
# Self-test:
#   python3 .claude/hooks/compact-handoff.py --test
# Siblings: orphan-process-report.py (the other SessionStart hook);
# .claude/skills/flush-state (the flush this pairs with).

import json
import sys

# Claude Code caps hook output injected into context at 10,000 characters.
OUTPUT_CAP = 10000

# The smallest auto-compact window Claude Code accepts.  Below it a session
# has nothing worth compacting, so a cold resume stays quiet.
COLD_FLOOR_TOKENS = 100000

PRE_COMPACT = """\
Compaction instructions for this repository. They add to any the user typed.

This session keeps its state on disk. If it wrote a pre-compact state block \
in this sitting (a /flush-state run, a "STATE BEFORE COMPACT" or "NEXT \
SITTING" block, a "STATE NOTE ADDENDUM", a "RESUME HERE" block), that block is \
the record and the summary is only the way back to it:

1. Name the session's role and tab name, its kickoff path, the state file's \
path, and the newest block's heading copied exactly, with the block's own \
re-read order.
2. Do not restate what that block holds.
3. List everything received, decided or promised AFTER that block was \
written: each message with its sender and what it asks; each ruling or \
operator word, marked first-hand or relayed; each step in progress and what \
it waits on.
4. Copy commit shas, sha256 hashes, PR numbers and paths exactly as they \
appear in the conversation, or leave them out. Never rebuild or shorten one \
from memory.
5. The flush itself is finished. Do not list it as a pending task or a next \
step.
6. If the block or the kickoff names a log of the user's words, name that \
file, and leave out only those of the user's messages that the conversation \
shows to be logged there. Quote every other one word for word, also one that \
the block restates, all that they typed after the block was written \
included. Quote every limit they set that still holds, also one that the \
block states, unless the conversation shows that this limit is in a file \
that the block or the kickoff names for the limits: then name that file and \
say that it is to be read before acting on anything. A log of their words is \
not such a file. If neither names such a log, list the messages.

If no such block was written, write a full summary and keep: the active \
kickoff path, the commit table state, the modified files, the gate commands, \
and every question still unanswered.
"""

AFTER_COMPACT = """\
This session was just compacted. Before acting on anything, including \
messages that arrived during the compaction:

1. If the summary names a pre-compact state block, re-read that block from \
disk by line range (never the whole state file), then every entry after it. \
Read as well, before acting, any file that the summary names as holding the \
user's limits. Never read a log of their words whole.
2. Treat every sha, hash and line number in the summary as unverified until \
it is re-read from disk.
3. Any /flush-state instruction is over. Handle new messages as your kickoff \
says, not as flush entries.
"""


def respond(data):
    """What to print for one hook input: a string, or None for nothing."""
    event = data.get("hook_event_name")
    if event == "PreCompact":
        return PRE_COMPACT
    if event != "SessionStart":
        return None
    source = data.get("source")
    if source == "compact":
        return json.dumps({"hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": AFTER_COMPACT,
        }})
    if source != "resume" or data.get("prompt_cache_likely_expired") is not True:
        return None
    # A large session resumed cold: one line for the operator.
    tokens = data.get("context_tokens")
    if not isinstance(tokens, int) or isinstance(tokens, bool) or tokens < COLD_FLOOR_TOKENS:
        return None
    cost = data.get("estimated_cache_write_usd")
    # The harness's own estimate, shown as given: no arithmetic on money here.
    priced = " (about ${} to re-cache on this model)".format(cost) if cost is not None else ""
    return json.dumps({"systemMessage": (
        "Prompt cache has likely expired and this session holds {:,} tokens{}. "
        "Cheaper: /model sonnet, then /compact, then /model back.".format(tokens, priced))})


def main():
    try:
        data = json.load(sys.stdin)
        if not isinstance(data, dict):
            return 0
        out = respond(data)
    except Exception:
        return 0  # fail OPEN
    if out:
        sys.stdout.write(out if out.endswith("\n") else out + "\n")
    return 0


# ---------------------------------------------------------------------------
# Self-test.


def run_tests():
    import subprocess

    failures = 0

    def report(name, ok):
        nonlocal failures
        print("{}  {}".format("PASS" if ok else "FAIL", name))
        if not ok:
            failures += 1

    def run(stdin_text):
        r = subprocess.run([sys.executable, __file__], input=stdin_text,
                           capture_output=True, text=True, timeout=10)
        return r.returncode, r.stdout

    def event(name, **fields):
        return json.dumps(dict({"hook_event_name": name, "session_id": "s",
                                "transcript_path": "/t.jsonl", "cwd": "/"}, **fields))

    # PreCompact: plain text, for both triggers, whatever the user typed.
    for trigger, typed in (("manual", None), ("manual", "keep the plan"), ("auto", None)):
        code, out = run(event("PreCompact", trigger=trigger, custom_instructions=typed))
        report("PreCompact {} typed={!r}: the instruction, as plain text".format(trigger, typed),
               code == 0 and out == PRE_COMPACT and not out.lstrip().startswith("{"))
    report("PreCompact text names the block headings the sessions use",
           all(s in PRE_COMPACT for s in ("STATE BEFORE COMPACT", "NEXT SITTING",
                                          "STATE NOTE ADDENDUM", "RESUME HERE")))
    report("PreCompact text keeps the old preserve list for a session with no block",
           all(s in PRE_COMPACT for s in ("kickoff path", "commit table", "modified files",
                                          "gate commands")))
    cut = "If no such block was written"
    with_block = PRE_COMPACT.split(cut)[0]
    report("PreCompact text, for a session with a block: names the log and the limits file, quotes what is not there",
           PRE_COMPACT.count(cut) == 1 and all(s in with_block for s in (
               "names a log of the user's words, name that file",
               "only those of the user's messages that the conversation shows to be logged there",
               "Quote every other one word for word, also one that the block restates, all that they typed after the "
               "block was written included",
               "Quote every limit they set that still holds, also one that the block states, unless the "
               "conversation shows that this limit is in a file that the block or the kickoff names for the "
               "limits: then name that file and say that it is to be read before acting on anything. "
               "A log of their words is not such a file.",
               "If neither names such a log, list the messages")))
    report("the text after a compaction has the file of the user's limits read before acting, never the log whole",
           "Read as well, before acting, any file that the summary names as holding the user's limits. "
           "Never read a log of their words whole." in AFTER_COMPACT)
    report("both texts fit under the hook output cap",
           len(PRE_COMPACT) < OUTPUT_CAP and len(AFTER_COMPACT) < OUTPUT_CAP)

    # SessionStart after a compaction: the re-read rule as additionalContext.
    code, out = run(event("SessionStart", source="compact", model="m"))
    try:
        parsed = json.loads(out)
    except ValueError:
        parsed = {}
    specific = parsed.get("hookSpecificOutput", {})
    report("SessionStart compact: additionalContext carries the re-read rule",
           code == 0 and specific.get("hookEventName") == "SessionStart"
           and specific.get("additionalContext") == AFTER_COMPACT
           and "systemMessage" not in parsed)

    # SessionStart on resume: one line for the operator, only when cold AND large.
    cold = dict(source="resume", prompt_cache_likely_expired=True,
                context_tokens=700000, estimated_cache_write_usd=4.38)
    code, out = run(event("SessionStart", **cold))
    try:
        parsed = json.loads(out)
    except ValueError:
        parsed = {}
    message = parsed.get("systemMessage", "")
    report("resume, cold and large: a systemMessage with the size, the estimate and the recipe",
           code == 0 and "700,000 tokens" in message and "$4.38" in message
           and "/model sonnet, then /compact" in message
           and "hookSpecificOutput" not in parsed)
    code, out = run(event("SessionStart", **dict(cold, estimated_cache_write_usd=None)))
    report("resume, cold and large, no estimate: still one line, no price",
           code == 0 and "700,000 tokens" in out and "$" not in out)
    for name, change in (
            ("warm", dict(prompt_cache_likely_expired=False)),
            ("cold but under the floor", dict(context_tokens=COLD_FLOOR_TOKENS - 1)),
            ("no cache field", dict(prompt_cache_likely_expired=None)),
            ("no token count", dict(context_tokens=None)),
            ("a non-integer token count", dict(context_tokens="700000")),
            ("a truthy non-boolean cache field", dict(prompt_cache_likely_expired="yes"))):
        code, out = run(event("SessionStart", **dict(cold, **change)))
        report("resume, {}: nothing".format(name), code == 0 and out == "")
    code, out = run(event("SessionStart", **dict(cold, context_tokens=COLD_FLOOR_TOKENS)))
    report("resume, cold and exactly at the floor: a line", code == 0 and "systemMessage" in out)

    # Everything else is silent, and nothing ever fails closed.
    for name, text in (
            ("SessionStart startup", event("SessionStart", source="startup")),
            ("SessionStart clear", event("SessionStart", source="clear")),
            ("SessionStart with no source", event("SessionStart")),
            ("PostCompact", event("PostCompact", trigger="manual", compact_summary="x")),
            ("SessionEnd", event("SessionEnd", reason="clear")),
            ("an event with no name", json.dumps({"source": "compact"})),
            ("a JSON list", "[1, 2]"),
            ("malformed JSON", "{not json"),
            ("empty stdin", "")):
        code, out = run(text)
        report("{}: exit 0, nothing printed".format(name), code == 0 and out == "")

    print("{} failure(s)".format(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main())
