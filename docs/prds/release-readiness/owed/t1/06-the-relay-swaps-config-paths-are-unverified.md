# owed/release-readiness/t1/06 — The relay swap's config paths are unverified
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-11-06 — PR #817's review (run 42162201654, finding 6), rr-w3-ceremony-fixes builder
> **Fixed:** PR #820 (2026-11-07) — merged at `d04b9e0f` (the date is UTC); the operator's ruled fix (rr-beta2-sync-13), the first candidate in the approved wording (rr-w3-ceremony-fixes-1, -7, -8, -10 to -13): the re-root runbook's §3.6 derives the `--config` path from `systemctl cat proxenos-agora` and records that file's `root_pub` and `boot_snapshot` lines; §10 reads R and S from that record (never typed), refuses an empty or non-plain-path value, re-reads the unit and the live lines and diffs them against the record before anything on fsn1 changes, installs to R and S, and reads the installed bytes back before the restart (`040d3317`, `c701cc44`, `ce6a9e34`, `e8a70a23`); deviations beyond the candidate, from #820's review rounds: `C` is derived the same way, every value bound for fsn1's shell is checked as a plain absolute path and quoted, and §10 refuses a non-digit E2 or a snapshot that does not verify under the new root at exactly E2 (`b459b731`, `25b56f00`); proof: the live run at W3's §10, 2026-11-13 21:30:38Z, where fsn1's boot slot took the new root with its digest checks passing (W3's private record, cited, not copied); supporting, for the refusal cases the live run did not reach: the §10 blocks extracted verbatim and run against local stand-ins for `ssh`, `scp`, `install`, `systemctl` and `sha256sum` under bash and zsh, each refusal case stopping before fsn1 changed, recorded only in #820's description, with no durable in-tree home (the class owed t9/04 tracks), so §10's refusal branches are unproven in the tree; no pin: a manual runbook procedure.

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

Facts (the arbiter session, at `be3c0604`):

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
