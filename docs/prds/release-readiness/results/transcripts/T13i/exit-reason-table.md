# The AVF supervisor's exit reasons: the full table, for one ruling

Written 2026-11-01 ~21:5x PST by rr-avf-port-s3, against #796's head `4b40bfa4`. No code has changed.
Item 1 of the S3 kickoff; your structural ruling of ~21:20 PST, relayed by proxenos-cf.

## What you are ruling on

Today the three arms of the macOS supervisor each decide part of the reason they record. You ruled that one
pure function decides it. Writing out every input combination found **three groups of rows where the ruled order
does not settle the answer, or where the code on the branch disagrees with what its own doc says**. Everything
else follows the order you already ruled.

**One ruling is needed: Option 1, 2 or 3 below** (or your own mix of U1, U2 and U3). I recommend Option 1.

Option 1 changes 18 reachable cells of the 96. No existing test row changes under any option.

## The ruled order

`Error` state > the Paused reason > `WallClockExceeded` (a wall-clock stop was sent) > `Killed { 9 }` (destroy's
stop was sent) > `Graceful`. Sources: the T7i close text, rr-avf-port-s2-8 (1), rr-avf-port-s2-14 (2) = A.

## The flagged rows

### U1: the poll saw Paused, and the re-read under the gate then reads Stopped (row C3)

Today this records `Graceful`, or `Killed 9` with the destroy hint. Measured on `4b40bfa4`. The next arm along
disagrees: if the same VM reads Paused at the re-read and the guard then finds it Stopped (row E3), it records
Paused.

This is a real gap between the code and its doc. Your pick under rr-avf-port-s2-14 (2) was recorded as the order
standing "on all three arms", and the module doc says "a Paused VM that a destroy's late stop then stopped records
the Paused reason, not `Killed { 9 }`". Row C3 with the hint does the opposite. It affects the label only, so I am
not calling it a MAJOR; that is your call.

How it is reached: destroy holds the cleanup mutex through its stop, for up to 12 s (`STOP_BUDGET`). The poll reads
Paused and the supervisor queues on that mutex. Destroy's stop goes out without an answer in time and leaves the
hint. The supervisor then gets the mutex and re-reads Stopped. Without destroy, the window is the few moments
between the poll's read and the re-read. This path assumes the framework lets a Paused VM stop (`canStop` true);
that is not measured, and every Paused row rests on the same assumption.

The unclear part: no stop attempt had started, and the module doc words the reason as "if a Paused VM **started the
stop**". So the row is not covered by that wording, though it is covered by the "all three arms" sentence.

### U2: a wall-clock attempt failed, and a later read saw Paused (rows A5, C5, E5, F5)

Today the supervisor discards that read: "the first attempt's cause decides, and later attempts keep it". So the
row records as if the pause never happened. Measured on `4b40bfa4` at the guard and handler arms:

- E5, nothing sent: `Graceful`. This is the sharpest row, because the code's own comment on the guard arm says "a
  paused guest stops nothing itself". It is the same class as the fourth delta's finding 1 ("a Paused VM's stop
  read `Graceful`").
- E5, sent: `WallClockExceeded`.
- F5: `WallClockExceeded`, sent or not.

The unclear part: the order puts Paused above `WallClockExceeded`, and a pause seen as the wall clock first fires
already wins (row F2, pinned). The first-cause rule is a code comment from a T7i-era review fix (`04bd28ec`,
2026-10-21). I found no ruling of yours on it in the T7i close text, the questions file or its archive. No test pins
these rows.

How it is reached: a stop that keeps failing, on a VM that then pauses. We never call `pause`, and no live pin
reaches a Paused VM.

### U3: a stop marked sent with no attempt yet (the *n/r* cells: rows A1 to F3, the "Sent" columns)

These 24 cells cannot happen. Both sent flags are only set by a supervisor attempt, and that attempt sets `enforcing`
first:

- `stop_sent` is set beside `enforcing` in the same arm (`vm_supervisor_task.rs:518-519`).
- `late_sent` is only stored by a late task after the attempt returned `Err`, and that store waits on the mutex the
  supervisor holds across the attempt (`:433`, `store_under_gate`).

A pure function still has to answer them. The order says a sent wall-clock stop is `WallClockExceeded`; today's code
ignores `sent` when there is no attempt. No behaviour changes either way. 18 of the 24 already agree, and the 6
that differ are marked.

## The options

### Option 1 (recommended): one rule, no arm logic

U1 = Paused. U2 = Paused: any read that says Paused counts, and stays counted. U3 = the order's answer.

The function is then five lines and the arm is not an input, except that a handler's answer means this attempt's
stop was sent:

```rust
if errored          { BackendError("avf error state") }
else if paused_seen { BackendError("vm entered paused state unexpectedly") }
else if wall_clock_sent_or_answered { WallClockExceeded }
else if destroy_sent { Killed { signal: 9 } }
else                { Graceful }
```

- **For:** the arms cannot disagree, because nothing is left for them to decide. It removes C3's contradiction and
  E5's false `Graceful`. It also removes the class of edge each of the last three deltas found.
- **Against:** it changes labels on 18 reachable cells beyond what you ruled explicitly. It adds one small piece of
  state, because the poll must note a Paused read while a stop is being enforced. Retry pacing does not change: Paused
  stays non-terminal while enforcing. A sandbox past its wall clock that also paused reads as a backend error instead
  of `WallClockExceeded`, though that is already what happens when the pause comes first.
- **Scope:** my estimate is about 60 lines in `vm_supervisor_task.rs`, plus the table test and three rig rows for C3
  and row 5.
- **One-way door:** no. No schema, audit kind or new string; rows already recorded stay as they are.
- **Regret risk:** low. If a framework path ever passes through Paused during a normal stop, those stops would read
  as backend errors. I have not seen one, and the same stop would already read that way when Paused comes first.

### Option 2: fix the contradiction, keep first-cause

U1 = Paused. U2 = today. U3 = the order's answer.

- **For:** changes only 2 reachable cells, and adds no state. The code then matches its doc on all three arms.
- **Against:** E5's `Graceful` on a paused VM stays, pinned as correct, and the function needs a trigger input and a
  first-cause rule. Row 5 is the likeliest source of a further finding, so its rationale must be stated.
- **Scope:** my estimate is about 40 lines, plus the table test and one rig row for C3 and one for each row 5 arm.
- **One-way door:** no.
- **Regret risk:** medium-low. It is cheap to move to Option 1 later, at the cost of another round.

### Option 3: pin today exactly

U1 = today. U2 = today. U3 = today.

- **For:** no behaviour change at all; the commit is purely structural.
- **Against:** the function has to take the arm as an input, so that C3 and E3 can differ, which is the per-arm
  logic you ruled out, moved rather than removed. The module doc's "all three arms" and s2-14 (2)'s record would have
  to be corrected to exclude C3.
- **Scope:** my estimate is about 40 lines, plus the table test and rig rows pinning C3 and row 5 as they are.
- **One-way door:** no.
- **Regret risk:** medium. It records `Killed 9` on a row you ruled should be Paused.

### What all three share

Who sees a difference: the sandbox row's `termination_reason` and the `termination_reason` string on
`sandbox.unexpected_termination`, on macOS only. No migration, audit kind, wire tag or new reason string.
`destroy()`'s own `Killed { 9 }` is unaffected, as it never goes through this function.

## The inputs

Everything the three arms read at `4b40bfa4`:

- **Which arm closes, and what state it read:** the poll (`Stopped`, `Error`), the re-read under the gate (`Stopped`,
  `Error`), the `canStop` guard (`ObservedStopped`), the stop's handler (`Ok(Stopped)`). The guard and the handler
  have no `Error` row: a refusal on an errored VM is an unconfirmed attempt, and the next read records the `Error`.
- **What came before:** `enforcing`, the trigger of the first failed attempt.
- **What this round saw:** the poll returned Paused, or the re-read said Paused. Only used when no attempt failed yet.
- **Sent:** `stop_sent || late_sent`, read at the close.
- **The destroy hint:** `gate.destroy_signalled`, read at the close.

One input is read but discarded today, which is U2: a Paused read during enforcement.

Under option 1, `sent` and the hint are still read at each close under the mutex, so the t13/40 window is unchanged.

## What writes no row (outside the function)

- `gate.destroy_owns_cleanup` set: the supervisor exits silently, and destroy owns the row.
- A read that observed nothing (it panicked, `None`): the poll polls on; at the re-read the stop attempt goes ahead.
- A non-terminal state (`Running`, `Starting`, `Stopping`, `Pausing`, `Resuming`, `Saving`, `Restoring`, and `Paused`
  while enforcing): no close.
- A stop that fails (`Err`): nothing recorded, nothing released, retried on the backoff.

## The full table

Every combination: 6 sections, 120 cells; 96 reachable, 24 not (*n/r*). All are computed by
`.claude/rr-avf-port-s3-table-gen.py` from a model of the arms, not typed by hand.

How to read a cell: a single word means today's code and Option 1 agree. `Graceful → **Paused** (U1)` means today
records `Graceful`, Option 1 records Paused, and U1 is the flag. Options 2 and 3 are the same table with the U2 cells,
or all flagged cells, left at today's value.

A row's number means the same thing in every section, so sections without a given case skip that number.

"Sent" is a wall-clock stop known to have gone out: `stop_sent || late_sent`. "Destroy hint" is
`destroy_signalled`. `Paused` stands for `BackendError("vm entered paused state unexpectedly")`, `Error` for
`BackendError("avf error state")`, `WallClock` for `WallClockExceeded`, `Killed 9` for `Killed { signal: 9 }`.

Section F's "nothing sent" columns are the attempt that just got its answer: that attempt's stop was sent, so `sent`
describes the attempts before it. This is why F1 and F4 record `WallClock` even there.

### A. The poll read Stopped

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| A1 | No attempt yet | Graceful | Killed 9 | *n/r* Graceful → **WallClock** (U3) | *n/r* Killed 9 → **WallClock** (U3) |
| A4 | Wall-clock attempt(s) failed; no later read saw Paused | Graceful | Killed 9 | WallClock | WallClock |
| A5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | Graceful → **Paused** (U2) | Killed 9 → **Paused** (U2) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) |
| A6 | A Paused VM started the first attempt, which failed | Paused | Paused | Paused | Paused |

### B. The poll read Error

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| B1 | No attempt yet | Error | Error | *n/r* Error | *n/r* Error |
| B4 | Wall-clock attempt(s) failed; no later read saw Paused | Error | Error | Error | Error |
| B5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | Error | Error | Error | Error |
| B6 | A Paused VM started the first attempt, which failed | Error | Error | Error | Error |

### C. The re-read under the gate read Stopped

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| C1 | No attempt yet: the wall clock fired; the re-read did not say Paused | Graceful | Killed 9 | *n/r* Graceful → **WallClock** (U3) | *n/r* Killed 9 → **WallClock** (U3) |
| C3 | No attempt yet: the poll saw Paused | Graceful → **Paused** (U1) | Killed 9 → **Paused** (U1) | *n/r* Graceful → **Paused** (U3) | *n/r* Killed 9 → **Paused** (U3) |
| C4 | Wall-clock attempt(s) failed; no later read saw Paused | Graceful | Killed 9 | WallClock | WallClock |
| C5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | Graceful → **Paused** (U2) | Killed 9 → **Paused** (U2) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) |
| C6 | A Paused VM started the first attempt, which failed | Paused | Paused | Paused | Paused |

### D. The re-read under the gate read Error

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| D1 | No attempt yet: the wall clock fired; the re-read did not say Paused | Error | Error | *n/r* Error | *n/r* Error |
| D3 | No attempt yet: the poll saw Paused | Error | Error | *n/r* Error | *n/r* Error |
| D4 | Wall-clock attempt(s) failed; no later read saw Paused | Error | Error | Error | Error |
| D5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | Error | Error | Error | Error |
| D6 | A Paused VM started the first attempt, which failed | Error | Error | Error | Error |

### E. The stop's `canStop` guard found the VM Stopped (`ObservedStopped`)

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| E1 | No attempt yet: the wall clock fired; the re-read did not say Paused | Graceful | Killed 9 | *n/r* WallClock | *n/r* WallClock |
| E2 | No attempt yet: the wall clock fired; the re-read said Paused | Paused | Paused | *n/r* Paused | *n/r* Paused |
| E3 | No attempt yet: the poll saw Paused | Paused | Paused | *n/r* Paused | *n/r* Paused |
| E4 | Wall-clock attempt(s) failed; no later read saw Paused | Graceful | Killed 9 | WallClock | WallClock |
| E5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | Graceful → **Paused** (U2) | Killed 9 → **Paused** (U2) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) |
| E6 | A Paused VM started the first attempt, which failed | Paused | Paused | Paused | Paused |

### F. The stop's handler answered (`Ok(Stopped)`)

| Row | What came before this close | Nothing sent, no hint | Nothing sent, destroy hint | Sent, no hint | Sent, destroy hint |
|---|---|---|---|---|---|
| F1 | No attempt yet: the wall clock fired; the re-read did not say Paused | WallClock | WallClock | *n/r* WallClock | *n/r* WallClock |
| F2 | No attempt yet: the wall clock fired; the re-read said Paused | Paused | Paused | *n/r* Paused | *n/r* Paused |
| F3 | No attempt yet: the poll saw Paused | Paused | Paused | *n/r* Paused | *n/r* Paused |
| F4 | Wall-clock attempt(s) failed; no later read saw Paused | WallClock | WallClock | WallClock | WallClock |
| F5 | Wall-clock attempt(s) failed; a later read saw Paused (today that read is discarded) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) | WallClock → **Paused** (U2) |
| F6 | A Paused VM started the first attempt, which failed | Paused | Paused | Paused | Paused |

### What was measured, and what was modelled

A throwaway probe over the production loop (`spawn_with`), not committed, ran at 21:48 PST on `4b40bfa4`
(log `.claude/logs/s3-probe-today.log`, patch `.claude/logs/s3-probe-today.patch`):

- C3: `Graceful` with no hint, `Killed { signal: 9 }` with it.
- E5: `Graceful` with the earlier attempt not sent, `WallClockExceeded` with it sent. No hint.
- F5: `WallClockExceeded` both ways. No hint.

The other cells are modelled from the code, and the 27 test rows below agree with the model. The other row 5 cells
and the hint columns of E5 and F5 are modelled, not measured.

## Existing test rows on this table

Each one lands on a cell, and none changes under any option. The generator asserts both, for today's code and for
Option 1. The 27 rows land on 21 of the 120 cells; the exhaustive table test adds the rest.

`observed_reason_precedence_table` has no arm, so its rows are shown on section A and B cells.
`a_vm_paused_at_the_wall_clock…` reaches F3 instead of F2 on a stalled runtime, with the same reason (its doc says
so). `a_destroy_claim_between_avf_attempts_owns_the_row` writes no row, so it is not in the table.

| Test | Row | Cell | Records |
|---|---|---|---|
| `observed_reason_precedence_table` | nothing | A1, nothing sent, no hint | Graceful |
| `observed_reason_precedence_table` | destroy sent | A1, nothing sent, hint | Killed 9 |
| `observed_reason_precedence_table` | wall clock, not sent | A4, nothing sent, no hint | Graceful |
| `observed_reason_precedence_table` | wall clock, not sent, destroy sent | A4, nothing sent, hint | Killed 9 |
| `observed_reason_precedence_table` | wall clock sent | A4, sent, no hint | WallClock |
| `observed_reason_precedence_table` | wall clock sent over destroy sent | A4, sent, hint | WallClock |
| `observed_reason_precedence_table` | paused over everything but error | A6, sent, hint | Paused |
| `observed_reason_precedence_table` | paused, nothing sent | A6, nothing sent, no hint | Paused |
| `observed_reason_precedence_table` | error over all | B6, sent, hint | Error |
| `observed_reason_precedence_table` | error alone | B1, nothing sent, no hint | Error |
| `a_dispatch_returning_after_its_timeout…` | no late Ok | A4, nothing sent, no hint | Graceful |
| `a_dispatch_returning_after_its_timeout…` | late Ok | A4, sent, no hint | WallClock |
| `a_polled_stop_after_an_unconfirmed_attempt…` | nothing was ever sent | A4, nothing sent, no hint | Graceful |
| `a_polled_stop_after_an_unconfirmed_attempt…` | the first attempt was sent | A4, sent, no hint | WallClock |
| `a_polled_stop_after_an_unconfirmed_attempt…` | a Paused VM started the stop | A6, sent, no hint | Paused |
| `a_polled_stop_after_an_unconfirmed_attempt…` | errored after a sent stop | B4, sent, no hint | Error |
| `a_polled_stop_after_an_unconfirmed_attempt…` | a Paused VM errored | B6, sent, no hint | Error |
| `a_stop_refused_on_a_stopped_vm…` | nothing had gone out | E1, nothing sent, no hint | Graceful |
| `a_stop_refused_on_a_stopped_vm…` | an earlier attempt sent | E4, sent, no hint | WallClock |
| `a_stop_refused_on_a_stopped_vm…` | a Paused VM started the attempt | E3, nothing sent, no hint | Paused |
| `a_stop_refused_on_a_stopped_vm…` | the same, destroy's stop had gone out | E3, nothing sent, hint | Paused |
| `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed` | the one row | A1, nothing sent, hint | Killed 9 |
| `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active` | first attempt not sent | F4, nothing sent, no hint | WallClock |
| `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active` | first attempt sent | F4, sent, no hint | WallClock |
| `repeated_avf_wall_clock_attempts_close_the_row_once` | the one row | F4, sent, no hint | WallClock |
| `a_vm_paused_at_the_wall_clock_records_the_paused_reason` | the one row | F2, nothing sent, no hint | Paused |
| `a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason` | the one row | F6, sent, no hint | Paused |

The live pins that end in a supervisor close (`a_guest_poweroff_is_observed_and_released`,
`a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released`,
`a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor`) record `Graceful`: no attempt and no
hint, on a cell no option changes.

## After your ruling

1. Build the function; the three arms call it and keep no precedence logic.
2. A table test enumerates every combination, and a splice proves a wrong row goes red.
3. Each rig row above stays, mapped onto the function's table.
4. Fable 5.1 pre-check lenses, then the delta over `7ada010c..<item 1's head>` (you call the model), then commit 5,
   whose wording describes the function.

## A note added afterwards (2026-11-01, ruled rr-avf-port-s3-5)

Everything above is the copy the operator ruled on, unchanged. The paths in "The full table" and "What was measured,
and what was modelled" were the worktree's scratch names. In the tree: the generator is `exit-reason-table-gen.py`,
the probe's patch `exit-reason-probe.patch` (applies at `4b40bfa4`) and its log `exit-reason-probe.log`, beside this
file. The log's two cargo `Compiling` lines are dropped because they carry a local path. Digests: `splices/BATCH.md`.
