# owed/release-readiness/t13/156 — A join's install-record rename was denied on the Windows CI runner

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-11 — #928's windows job (ci/watch-all-self-hosted-and-wipe-aside), arbiter triage rr-928-winred-1; number assigned by the orchestrator

## The gap

On the Windows CI runner saga, `join::install::tests::a_join_stopped_at_any_point_is_refused_again_and_cleaned_by_leave`
(proxenos-daemon, `crates/proxenos-daemon/src/join/install_tests.rs`) failed on both of nextest's tries, panicking
at install_tests.rs:94:9. The join's step "mark the root key in the join's install record"
(`crates/proxenos-daemon/src/join/install.rs:392`) renames onto `<temp>\state\mesh\join-install.json` and got
"Access is denied (os error 5)". Seen in #928's windows job 149801804661 (run 48731513747) at d98d2018.
#928 changes no Rust; main at 41fe01b7 was green on the same lane.

## Bounds

- Seen once, on saga (two tries in one job). The rate is unknown.
- The same night, saga's runner lost its connection to GitHub during the scheduled nightly-cache-refresh's
  `refresh-windows` (run 48733750552, job 149809024718, 2026-12-11T07:07Z to 07:33Z, in its rustdoc step; the
  job's log is gone). The operator reports saga most likely rebooted to install Windows updates (not
  measured), and paused its updates for about two weeks from 2026-12-11. Whether the reboot relates to the
  rename's denial is not known.
- The cause is NOT established. Two candidates, neither measured:
  - another process holding a handle on the destination or its temp without share-delete (an indexer or
    antivirus scanning the fresh file), which Windows reports as access denied on the rename;
  - the code's own open handle on the record at the rename (a product race in the join's install record),
    which would reach a real seat too.

## Candidate fix

- First find which handle blocks the rename (for example, on saga after a red run, or by a loop of the test
  under a handle tracer), then choose: if it is the code's own handle, close it before the rename (a product
  fix with a pin); if it is a scanner, a bounded retry on ERROR_ACCESS_DENIED for this rename, or the runner's
  exclusion for its temp folder.

**Update, 2026-12-21: CI now hides this failure, and the cause is narrower.**

- **CI no longer shows it.** Since #981 the self-hosted Windows lane keeps its tests' temp files in a folder Defender skips, as a named mask (rr-windows-test-temp-1). A green lane is no evidence about this item while the mask is on, and "on saga after a red run" (above) no longer works as a way to find the handle. The mask ends in the PR that fixes this item.
- **What a probe on that runner showed.** While Defender scanned the folder, a rename over a freshly hard-linked file was refused with "Access is denied" in 38 of 36,860 tries, and in 0 of 46,075 while the folder was excluded. In a second probe, placing the first file by a rename that refuses a taken name gave 0 refusals in 27,909 tries, beside 41 in 27,302 for the hard link. The holder was named only as System. Neither probe is proxd; that the join tests fail for this reason is inferred.
- **The candidate fix above is replaced.** No retry on the rename, and no exclusion. On Windows the join's first record is placed by a rename that refuses a taken name. The operator decided this on 2026-12-21; its ledger entry comes with the fix. Not built yet.
