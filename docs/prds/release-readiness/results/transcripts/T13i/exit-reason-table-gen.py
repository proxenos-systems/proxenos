#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Generates the table section of the exit-reason doc (item 1, S3). Models today's
# arms from vm_supervisor_task.rs at 4b40bfa4 and the recommended chain; every cell
# is computed, none typed by hand. Prints markdown and counts.

G, K, W, P, E = "Graceful", "Killed 9", "WallClock", "Paused", "Error"

# Histories: what came before this close.
HIST = {
    "no": "No attempt yet",
    "wc": "Wall-clock attempt(s) failed; no later read saw Paused",
    "wp": "Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded)",
    "pa": "A Paused VM started the first attempt, which failed",
}
# Round causes, only for "no attempt yet" on the arms that run after the poll returned.
CAUSE = {
    "dl": "the wall clock fired; the re-read did not say Paused",
    "dp": "the wall clock fired; the re-read said Paused",
    "pp": "the poll saw Paused",
}


def today_observed(errored, trig, sent, d):
    """observed_reason, vm_supervisor_task.rs:379."""
    if errored:
        return E
    if trig == "P":
        return P
    if trig == "W" and sent:
        return W
    if d:
        return K
    return G


def enforcing(h):
    return {"no": None, "wc": "W", "wp": "W", "pa": "P"}[h]


def today(arm, h, c, s, d):
    e = enforcing(h)
    if arm == "polled":
        return today_observed(False, e, s, d)
    if arm == "polled-error":
        return today_observed(True, e, s, d)
    if arm == "reread":
        return today_observed(False, e, s, d)  # the round's cause is not read here
    if arm == "reread-error":
        return today_observed(True, e, s, d)
    cause = "P" if c in ("dp", "pp") else "W"
    trig = e or cause  # enforcing.unwrap_or(...)
    if arm == "guard":
        return today_observed(False, trig, s, d)
    if arm == "answered":
        return W if trig == "W" else P  # trigger.reason()
    raise AssertionError(arm)


def proposed(arm, h, c, s, d):
    """The recommended chain: one rule, no arm logic."""
    if arm.endswith("error"):
        return E
    paused_seen = h in ("wp", "pa") or c in ("dp", "pp")
    sent = s or arm == "answered"
    if paused_seen:
        return P
    if sent:
        return W
    if d:
        return K
    return G


ARMS = [
    ("polled", "A. The poll read Stopped", "polled", ["no", "wc", "wp", "pa"]),
    ("polled-error", "B. The poll read Error", "polled-error", ["no", "wc", "wp", "pa"]),
    ("reread", "C. The re-read under the gate read Stopped", "reread", ["dl", "pp", "wc", "wp", "pa"]),
    ("reread-error", "D. The re-read under the gate read Error", "reread-error", ["dl", "pp", "wc", "wp", "pa"]),
    ("guard", "E. The stop's `canStop` guard found the VM Stopped (`ObservedStopped`)", "guard",
     ["dl", "dp", "pp", "wc", "wp", "pa"]),
    ("answered", "F. The stop's handler answered (`Ok(Stopped)`)", "answered",
     ["dl", "dp", "pp", "wc", "wp", "pa"]),
]
PREFIX = {"polled": "A", "polled-error": "B", "reread": "C", "reread-error": "D", "guard": "E", "answered": "F"}
ROWNUM = {"no": "1", "dl": "1", "dp": "2", "pp": "3", "wc": "4", "wp": "5", "pa": "6"}


def flag(arm, h, c, s, d, t, p):
    if t == p:
        return None
    unreachable = h == "no" and s
    if unreachable:
        return "U3"
    if h == "wp":
        return "U2"
    if arm == "reread" and c == "pp":
        return "U1"
    raise AssertionError((arm, h, c, s, d, t, p))


counts = dict(cells=0, reachable=0, unreachable=0, differ=0, U1=0, U2=0, U3=0)
out = []
for arm, title, _, rows in ARMS:
    out.append(f"### {title}\n")
    out.append("| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |")
    out.append("|---|---|---|---|---|---|")
    for key in rows:
        if key in CAUSE:
            h, c = "no", key
            label = f"No attempt yet: {CAUSE[key]}"
        else:
            h, c = key, None
            label = HIST[key]
        rid = PREFIX[arm] + ROWNUM[key]
        cells = []
        for s in (False, True):
            for d in (False, True):
                t = today(arm, h, c, s, d)
                p = proposed(arm, h, c, s, d)
                u = flag(arm, h, c, s, d, t, p)
                counts["cells"] += 1
                unreachable = h == "no" and s
                counts["unreachable" if unreachable else "reachable"] += 1
                if u:
                    counts["differ"] += 1
                    counts[u] += 1
                txt = t if t == p else f"{t} → **{p}** ({u})"
                cells.append(f"*n/r* {txt}" if unreachable else txt)
        out.append(f"| {rid} | {label} | " + " | ".join(cells) + " |")
    out.append("")

print("\n".join(out))
print(f"<!-- counts: {counts} -->")
assert counts["cells"] == 120 and counts["reachable"] == 96 and counts["unreachable"] == 24

# The rig rows on 4b40bfa4, each mapped to its cell: (test, row, section, key, sent, hint, want).
RIG = [
    ("observed_reason_precedence_table", "nothing", "polled", "no", 0, 0, G),
    ("observed_reason_precedence_table", "destroy sent", "polled", "no", 0, 1, K),
    ("observed_reason_precedence_table", "wall clock, not sent", "polled", "wc", 0, 0, G),
    ("observed_reason_precedence_table", "wall clock, not sent, destroy sent", "polled", "wc", 0, 1, K),
    ("observed_reason_precedence_table", "wall clock sent", "polled", "wc", 1, 0, W),
    ("observed_reason_precedence_table", "wall clock sent over destroy sent", "polled", "wc", 1, 1, W),
    ("observed_reason_precedence_table", "paused over everything but error", "polled", "pa", 1, 1, P),
    ("observed_reason_precedence_table", "paused, nothing sent", "polled", "pa", 0, 0, P),
    ("observed_reason_precedence_table", "error over all", "polled-error", "pa", 1, 1, E),
    ("observed_reason_precedence_table", "error alone", "polled-error", "no", 0, 0, E),
    ("a_dispatch_returning_after_its_timeout…", "no late Ok", "polled", "wc", 0, 0, G),
    ("a_dispatch_returning_after_its_timeout…", "late Ok", "polled", "wc", 1, 0, W),
    ("a_polled_stop_after_an_unconfirmed_attempt…", "nothing was ever sent", "polled", "wc", 0, 0, G),
    ("a_polled_stop_after_an_unconfirmed_attempt…", "the first attempt was sent", "polled", "wc", 1, 0, W),
    ("a_polled_stop_after_an_unconfirmed_attempt…", "a Paused VM started the stop", "polled", "pa", 1, 0, P),
    ("a_polled_stop_after_an_unconfirmed_attempt…", "errored after a sent stop", "polled-error", "wc", 1, 0, E),
    ("a_polled_stop_after_an_unconfirmed_attempt…", "a Paused VM errored", "polled-error", "pa", 1, 0, E),
    ("a_stop_refused_on_a_stopped_vm…", "nothing had gone out", "guard", "dl", 0, 0, G),
    ("a_stop_refused_on_a_stopped_vm…", "an earlier attempt sent", "guard", "wc", 1, 0, W),
    ("a_stop_refused_on_a_stopped_vm…", "a Paused VM started the attempt", "guard", "pp", 0, 0, P),
    ("a_stop_refused_on_a_stopped_vm…", "the same, destroy's stop had gone out", "guard", "pp", 0, 1, P),
    ("a_destroys_sent_stop_labels_the_vm_it_then_stops_killed", "the one row", "polled", "no", 0, 1, K),
    ("an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active", "first attempt not sent", "answered", "wc", 0, 0, W),
    ("an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active", "first attempt sent", "answered", "wc", 1, 0, W),
    ("repeated_avf_wall_clock_attempts_close_the_row_once", "the one row", "answered", "wc", 1, 0, W),
    ("a_vm_paused_at_the_wall_clock_records_the_paused_reason", "the one row", "answered", "dp", 0, 0, P),
    ("a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason", "the one row", "answered", "pa", 1, 0, P),
]
print("\n<!-- RIG -->\n")
print("| Test | Row | Cell | Records |")
print("|---|---|---|---|")
seen = set()
COL = {(0, 0): "nothing sent, no hint", (0, 1): "nothing sent, hint", (1, 0): "sent, no hint", (1, 1): "sent, hint"}
for test, row, arm, key, s, d, want in RIG:
    h, c = ("no", key) if key in CAUSE else (key, None)
    t, p = today(arm, h, c, bool(s), bool(d)), proposed(arm, h, c, bool(s), bool(d))
    assert t == want, (test, row, t, want)
    assert p == want, (test, row, p, want)
    rid = PREFIX[arm] + ROWNUM[key]
    seen.add((rid, s, d))
    print(f"| `{test}` | {row} | {rid}, {COL[(s, d)]} | {want} |")
print(f"\n<!-- rig rows {len(RIG)}, distinct cells {len(seen)} -->")
