# future/0212 — The ask table's expired case races its own two-second expiry

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. `a_lapse_during_the_sheet_refuses_the_approval_marked_approved`
> (`crates/proxenos-daemon/src/grants/signing/ask_tests.rs`) failed its first try on the
> self-hosted macOS runner (2026-10-07, run 37606287098, job 112742526647): `timed out waiting
> for a request` at the rig's `until` after 21.887 s, then passed its retry in 7.498 s. The
> wait was never the limit. The `expired` case installs its allowance with `expires_in(2)` on a
> whole-second clock, so the ask has 1 to 2 s from the install to its spend, and the spend runs
> after the fake helper (a freshly written `/bin/sh` puppet) answers `ready`. On that runner a
> fresh puppet's first exec takes up to about 2 s, so the spend can land after the expiry. It
> then refuses `grant_expired` before any request, and the helper is killed before it writes
> one. Every `Rig::new` ask also ends at its own 6 s deadline, before the rig's ~10 s wait runs
> out, so no longer wait could have caught the request. The miss is routine there: 19 of 54
> fulla first tries missed in CI (0 of 52 on Linux), and 7 of 10 runs missed with retries off.
> (Corrected 2026-10-07 by the fix PR's measurement; this item first said the rig gave a slow
> helper ten seconds.) `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`
> has the same shape with a 2 to 3 s window.
> **Resolved:** the 0211/0212 fix PR, branch `fix/0211-0212` (2026-10-07) — both lapse windows
> are now `LAPSE_SECS` from a whole-second install and lapse on the clock after the request;
> the rig's waits run to a 15 s deadline that names the wait, the elapsed time and the rows; see
> Resolution.
> **Trigger:** the next miss on any lane, or the next change to `ask_tests.rs`'s `Rig`.
> **Related:** the tests whose window starts at an install and must outlast a fresh helper's
> start: the `expired` case of the lapse table and the stale-set test (corrected; this field
> first named every test that waits through the rig's `until`).

## The fix, roughly

- Measure the helper's start-to-request time on the self-hosted runner under the gate's load,
  then replace the iteration count with a deadline sized from that measurement.
- Name the wait that ran out and the elapsed time in the panic, so the next miss says which
  step was slow.

*Corrected 2026-10-07 (the fix PR's investigation).* The first bullet cannot fix this miss.
The wait that ran out was not short: the ask had already ended. Its spend refused
`grant_expired` (`ask.rs`, the spend after `ready`), and the helper was killed on drop before
it wrote a request. A longer deadline only waits longer for a file that never appears. The fix
moves the lapse window instead. The measurement still sizes both numbers: the lapse window,
and the deadline. The second bullet stands, and the panic now also lists the rows the ask
wrote, so a miss says which step ended it.

## Resolution

**What shipped** (the PR's 0212 commit; everything is in `ask_tests.rs`):
- **`Rig::until`:**
  - It polls every 10 ms against a 15 s wall-clock deadline (`WAIT`).
  - Its panic names the wait, the elapsed time, the deadline, the helpers started and the
    grant rows written so far.
  - `nth_started` and `request` name their helper.
  - `Rig::with` asserts that every rig's ask (`timeout_secs` × `second`) ends `WAIT_SLACK`
    (3 s) before its waits do. So a wait that runs out means the ask ended without the step,
    never that the step was slow.
- **The lapse table's `expired` case:**
  - Its install lands on a whole second (`next_second`), with `expires_in(LAPSE_SECS)`, on a
    12 s ask.
  - It waits until `now_s() >= anchor + LAPSE_SECS`, instead of sleeping 2.6 s.
  - `install` returns the `now` it minted against.
- **The stale-set test:** the same shape. Its set is issued so that it goes stale exactly
  `LAPSE_SECS` after a whole-second install, and the test waits for the set to go stale.
- Each case prints its label to stderr, which nextest shows on a failing try.

**The measurement** (fulla, the self-hosted macOS runner, 2026-10-08 02:01–02:28Z):
- **Method:**
  - The CI nextest step ran verbatim, with `--retries 0`: 10 runs on base `b85462d5`, then
    10 on the fix.
  - The source was staged by `git archive` into a scratch tree with its own target dir, and
    built with the CI job's env.
  - A watchdog aborted any run when a CI job arrived; none did.
  - An env-gated instrumentation patch, never committed, logged every wait.
  - Box: macOS 26.6.2, 10 cores, nextest 0.9.143; load average about 5 during runs.

| | base | fix |
|---|---|---|
| lapse-table misses | 7 / 10 runs, all at "a request" in case `expired finite=false` | 0 / 10 |
| spawn→started (a fresh puppet's first exec) | n=780, median 584 ms, p95 1611, max 2006 | n=780, median 569, p95 1396, max 2022 |
| started→request | max 38 ms | max 48 ms |
| expired case: install→request | max 1431 ms (completed cases only) | max 1408 ms; smallest margin to the lapse 3592 of 5000 ms |
| stale case: install→request | max 1489 ms | max 1810 ms; smallest margin 3187 ms |

**Fidelity:** `approval::runner::tests::ready_is_ready` over ssh ran at median 1.219 s, max
1.642 s (n=10). In CI it runs at median 1.312 s, max 1.898 s (n=54), so the ssh context
reproduces the CI first-exec cost. Two `mesh_agent` tests fail in every ssh run, base and fix
alike (`Refused(upstream_unavailable)`), and pass in CI. That is specific to the ssh context,
unrelated, and not established why.

**Sizing:**
- **WAIT = 15 s:** the longest rig ask (12 s) plus `WAIT_SLACK`, which is the floor the
  assert sets. It is 7× the worst start-to-request (2.02 + 0.05 s).
- **LAPSE_SECS = 5:** about twice the worst first exec, leaving about 2.9 s of worst-case
  margin. 4 s would leave about 1.9 s; 6 s would cost about 4 s more per run.

**The deviation from the filed fix:** a deadline alone cannot fix this miss (see the
correction above). The measurement sized the lapse window as well as the deadline.

**Proofs:** hand splices, observed through panoptest `discriminate`; each file was restored
byte for byte.
- **S1 — withhold the puppet's request.** Run `20261008-020537Z-66079-000000`: `timed out
  waiting for a request from helper … after 15.01 s (deadline 15 s)`. The rows show the ask had
  ended at its own bound: `denied approval_timeout (… waited Some(6002) ms)`.
- **S2 — delay the puppet's `ready` by 2 s.**
  - On base (run `20261008-020618Z-68571-000000`): the exact CI signature, `ask_tests.rs:623:9:
    timed out waiting for a request`, deterministically.
  - On the fix: the test passes (24.3 s).
  - With `LAPSE_SECS = 2` on the fix (run `20261008-020740Z-72819-000000`): the panic follows
    `case: expired finite=true` and lists `denied grant_expired (approved None, … waited Some(2102)
    ms)`. So the next miss names its case and its ending.
- **S3 — the post-answer recheck reads the spend's clock instead of the live one.** Run
  `20261008-020820Z-74973-000000`: the expired case approves a lapsed allowance (`expected a
  refusal, got … Sign`). The fix keeps the case's pin on the live clock.
- **Local stability:** a_lapse and a_stale_set ran 20× each with `--retries 0`, 40/40 passed.

**Not done, with reasons:**
- `Rig::gone` stays a 100 × 50 ms poll. It returns a bool its callers assert, it waits on a
  kill, and nothing missed.
- The cause of the fresh puppet's first-exec cost on fulla (up to about 2 s, against about
  0.1 s locally) is not established.
- The same measurement found the same defect class in another rig: the agent door's
  `an_unanswered_ask_times_out_and_its_notice_carries_the_timeout` (a 1.5 s ask window) missed
  `a helper to start` in 2 of 20 runs. It is fixed in its own commit in the same PR.

**Review round** (the PR's `/review`, `claude-opus-5-5`, effort `high`):
- **`an_allowance_revoked_or_expired_while_queued_refuses_unspent`:** it gets the same shape.
  The install lands on a whole second, the window is exactly 2 s, and the test waits for the
  lapse instead of sleeping 2.6 s. No helper starts before that queue, so 2 s is ample.
  - Before the fix, installing at 0.9 s into a second and stalling 1.2 s made it fail:
    `timed out waiting for queued … denied grant_expired`, run `20261008-032211Z-33387-000000`.
  - After the fix, the same splice passes.
- **The agent door's rig: its `until` gets the same wait discipline.** That is a named 35 s
  deadline (its asks run 30 real seconds), and an assert that every ask it builds ends 3 s
  before an `until` does. Its other bounded waits are unchanged: `reply`/`exchange` wait 10 s
  on the client socket, and `gone` polls 5 s for a kill. None of them missed in the 20
  measured runs. (Corrected in review round 2; this line first said "the same wait
  discipline" for the whole rig.)
  - A 36 s ask trips the assert: run `20261008-032357Z-44449-000000`.
  - A withheld request gives `timed out waiting for its sheet after 35.00 s … denials so far:
    ["approval_timeout (waited Some(6002) ms)"]`: run `20261008-032411Z-45511-000000`.
- **Declined: an injectable clock in `ask.rs`.** That is the test clock seam in the production
  signing path the operator ruled against. The measured cost of the wall-clock windows is
  about +4 s per test in CI (`a_lapse` 16.2 s, the stale-set test 11.5 s).

**Review round 2** (a local `/code-review high` of the round-1 fix delta, `b7f1874e..89b744d1`):
- **The url/IDNA lockstep check reads cargo's resolved graph.** It uses `cargo tree --locked -p
  proxenos-grants -e normal,build --target all`, where it used to hand-parse the lock. That fixed:
  - a hint awk that printed no `cargo update` command under mawk, Debian's default awk;
  - the walk counting grants' dev-dependencies on the workspace side only;
  - a same-version fork from a `[patch]` passing as OK.

  Proofs:
  - The old hint printed nothing under mawk; the new one prints the command under busybox
    awk, mawk and gawk alike.
  - The root graph holds 51 dev-only lines with all edges, and 0 with normal and build.
  - A spike `[patch]` of `url` to a path copy at 2.5.8 gave a false OK on the old script; the
    new one FAILs, naming the source.
  - A real version split (`unicode-bidi` 0.3.17 in the spike) FAILs with the exact
    `--precise` command.
- **The queued case's 2 s window** now cites its measurement: the `queued` wait took at most
  13 ms (n=60) on the runner under the CI step's load.
- Both rigs' timeout panics print the wait as a number, or `-`, instead of `Some(…)`.
- **Declined:**
  - Shortening the door rig's 35 s `WAIT`: it must outlast its 30 s asks.
  - Sharing one `until` between the two rigs: the repo restates each test rig per module.
