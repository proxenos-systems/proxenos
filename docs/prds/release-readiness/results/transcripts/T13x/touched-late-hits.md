# T13x — the merged PRs and open branches the ordered `touched` cover flags

What the stricter rule of this PR (a `Re-verified:` trailer covers a pin's changes only up to its
own commit; rr-tooling-plan-1, rr-tooling-merge-read-1) reads on history that predates it. Merged
history takes no new trailer and nothing is re-run (rr-tooling-late-hits-1).

## The runs

Run 2026-11-26 on mac-dev with this PR's `tools/evidence/evidence.mjs` (`runs-2026-11-26.txt`,
written by `method/remeasure.mjs` and `method/open-branches.mjs`):

- **Merged PRs**, from 12:20:45 CST: every two-parent first-parent merge of `main` from 2026-10-15
  to 6926b8cf1d282b901def4f10eb2d4ed16cdd2011 (123 merges), each merge's second parent against its
  first. 160 pins were covered under the old rule; 157 stay covered; 3 on two PRs fail, because a
  commit after their trailer changes them.
- **Open PR branches**, from 12:27:53 CST, each against `origin/main` at
  514da7c30787fea5a00b83c2ef87307f13603440, with `main`'s `evidence.mjs` and this PR's:
  feat/stoa (7e52597f), release-readiness/beta-2 (285d358c), feat/join-j2-seat-join-step
  (5f4dfe73, merged by then), feat/join-r2b-relay-door (9eb5e9b8) and feat/coordinator-roles-part1
  (b4ce569b). The new rule flags nothing the old one did not; coordinator-roles-part1 has one pin
  uncovered under both.

## The three pins, and what changed after each trailer

Read from `git show` of each later commit:

- **#796, T7i `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active`**
  (`crates/proxenos-sandbox/src/backend/native_macos_vm.rs`). Trailer on de760bb5. Changed after it
  in 80699efa: one line, the stand-in stop's sent value, `retry.send(Ok(()))` became
  `retry.send(Ok(StopOutcome::Stopped))`. No assertion changed. Later in the same PR, record T13i's
  splice runs name this pin at 7afbb4eb (20261102-064543Z-71731-000000, met) and at f082987d
  (20261102-072408Z-77350-000000, met); both commits come after 80699efa.
- **#796, T7i `a_vm_paused_at_the_wall_clock_records_the_paused_reason`** (the same file). Trailer
  on de760bb5. Changed after it in 80699efa: one line, `stop.send(Ok(()))` became
  `stop.send(Ok(StopOutcome::Stopped))`. No assertion changed. T13i's splice runs name this pin at
  f082987d, after 80699efa: 20261102-072848Z-84192-000000, -072922Z-85000-, -072954Z-85799-,
  -073026Z-86656- and -073058Z-87577-000000, each met.
- **#715, T7d `a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause`**
  (`crates/proxenos-sandbox/src/backend/native_linux.rs`). Trailer on 68e704ba. Changed after it in
  7009fdb7: one assertion added, `assert_eq!(m.contains("usr/share/proxenos/apparmor/proxd"),
  !profile_present, …)`, the no-file hint's in-AppImage path; nothing removed. Record T7h's close
  text names this pin among the pins each red under a non-author verifier's splice, including "the
  profile-file filter broken both ways" (`docs/prds/release-readiness/README.md` Close texts, T7h's 0278 entry, its "Pinned by"; lines 2098-2108 at 495bba09); T7h's
  criteria rev, ff37f2d2, comes after 7009fdb7. Those splices predate the panoptest run-id rule
  (2026-10-29) and cite no run id, so whether one of them is the new assertion's is not shown.
