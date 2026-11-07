# owed/release-readiness/t1/06 — The relay swap's config paths are unverified
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-11-06 — PR #817's review (run 42162201654, finding 6), rr-w3-ceremony-fixes builder

*2026-11-06, ruled by the operator (rr-beta2-sync-13): severity medium; it gates W3. The fix is the first candidate below (the operator approved the exact wording, rr-w3-ceremony-fixes-1, and kept the pre-install config re-check). The wording changed by #820's review round 1 and its delta was approved too (rr-w3-ceremony-fixes-7, -8), and §10's later changes under rr-w3-ceremony-fixes-10 to -13.*

## The gap

`../../reroot-runbook.md` §3.6 recorded fsn1's live `root_pub` and
`boot_snapshot` from `/etc/proxenos-agora/agora.toml`, marked "(verify)". §10
installed the new root and boot snapshot to the hardcoded
`/etc/proxenos-agora/root-pub.sec1` and `/etc/proxenos-agora/snapshot.bin`,
not to the paths §3.6 recorded, and §10 is one-way (§13). If the live config
named other paths, agora would boot the OLD root after the restart, with the
old files left in place. That is visible right after the restart: §10's own
EXPECT (`boot-seeded slot loaded … epoch=$E2`) would show the wrong epoch.
But it shows only after the step the runbook calls one-way.

## Bounds

Facts (rr-arbiter-session, at `be3c0604`):

- Production's config is `/etc/proxenos-agora/config.toml`, not
  `agora.toml` (the fsn1 commands in `docs/beta/operator-runbook.md`).
- agora reads its paths from the `--config` file
  (`crates/proxenos-agora/src/main.rs`; `root_pub` and `boot_snapshot` in
  `crates/proxenos-agora/src/config.rs`).
- `boot_snapshot`'s live path is effectively measured by epoch 31's install;
  `root_pub`'s is UNMEASURED.

## Candidate fixes

- §3.6 takes the `--config` path from `systemctl cat proxenos-agora` and
  records the `root_pub` and `boot_snapshot` lines from that file; §10
  re-reads those lines and diffs them against the record before anything on
  fsn1 changes, installs to the recorded paths, and reads the installed
  bytes back before the restart. (The ruled fix.)
