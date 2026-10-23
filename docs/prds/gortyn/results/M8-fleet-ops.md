# gortyn/8 — the grant signings that carried decision 11's records: epoch 29 → 30 → 31, grant seq 11 → 12 → 13 (2026-10-15, 2026-10-22)

> The PRD's §Evidence plan, 8.5 → clause 4: the grant signing that carries decision 11's records,
> recorded in its own `M8-fleet-ops.md`. Q6b's dedicated signing carried them, not W3's signing 2
> (W3's signing could not be shared; Q6b re-ruled 2026-10-21 that phase-8's records take a
> dedicated small signing). It took two: records (a) and (b) on 2026-10-15, and record (c), with the admission (d)
> that its leg needs, on 2026-10-22, in one signing shared with gortyn/7.5's two allowances. A
> ceremony leaves no code, so this record and its transcripts are the only artifact. It records
> what was OBSERVED: no criteria, no verdict, and deliberately not an `M8.x.jsonl`. L3, which
> spends these records, is `M8.5.jsonl` + `M8.5-real-fleet.md`.
> Raw evidence: `transcripts/M8-ops/e30/` and `transcripts/M8-ops/e31/` (each ceremony directory
> minus the positive control's sandbox scratch). Runbook: `phase-1-grant-ceremony-runbook.md`.

## What happened

| | before | 2026-10-15 | 2026-10-22 |
|---|---|---|---|
| membership epoch | 29 | **30** | **31** |
| grant set seq | 11 | **12** | **13** |
| members | 5 | 5 (carried, keys verbatim; 0 new, 0 dropped) | 5 (the same) |
| every cert `not_after` | — | 2026-11-14T21:43:01Z | **2026-11-21T20:12:09Z** |
| records | 7 | 8: 6 carried byte-identical + (a) + (b); 1 revoked | 11: 7 carried byte-identical + A + B + (c) + (d); 1 revoked |
| relay ceiling | fsn1 | fsn1 | fsn1 |

The `not_after` values are mac-dev's `grant.set_aging` `cert_not_after_unix` at seq 12
(`1794692581`) and seq 13 (`1795291929`); odin-dev's `fleet status` reads the same seq-13 value.
Each is the signing's `issued_at_unix` + 30 d, the phone's re-mint window
(`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift`, `defaultValiditySeconds`). Every ceremony
re-mints every member cert, so the 10-22 signing also paid the certs-only re-mint owed by
2026-11-07. The next is owed about 7 days before 2026-11-21.

## The records

Decision 11's three, plus the admission the PRD did not list:

- **(a) `ssh-signing-mjolnir-github-1`** (10-15): seat mjolnir `605462cd`, subject `c6bd488e`
  (MJOLNIR\Dustin), key the phase-8 key `SHA256:d7j0Du43…AOs` (M8.0), requester mac-dev `47a22b92`
  only (`allow_self_requester: false`), `git` to GitHub's 3 host keys, `userauth`, standing
  (`human_in_loop: false`), no budget, until 2026-12-20T18:14:25Z.
- **(b) `ssh-mjolnir-from-mac-dev-incl-sandboxes-1`** (10-15): ssh-admission on mjolnir, dialer
  mac-dev, `ssh`, standing, until 2026-12-20T18:14:25Z.
- **(c) `ssh-signing-mac-dev-odin-dev-from-mjolnir-1`** (10-22): seat mac-dev, key
  `SHA256:17bkgg…3vVw` (the key of the standing `ssh-signing-mac-dev-odin-dev-1`), requester
  mjolnir only, `dustin` to odin-dev's 3 host keys, `userauth`, standing, no budget, **7 days**
  (until 2026-10-29T20:07:27Z). A NEW record, not a reissue: the two daily-use records stay
  unchanged.
- **(d) `ssh-odin-dev-from-mjolnir-1`** (10-22): ssh-admission on odin-dev, dialer mjolnir, `ssh`,
  standing, 7 days (the same window). Found while composing (c): L3 arm (3) dials odin-dev's
  `.mesh` from mjolnir, and the target's admission is enforced at every posture
  (`crates/proxenos-daemon/src/ssh.rs`, the module table and `KernelSshHandler::admit`). Decision
  11 named no admission for that leg.

The operator's rulings of 2026-10-22 (paraphrased): target odin-dev with two new records; mac-dev
serves its agent for L3 only, then stops; (c) and (d) run 7 days from the compose clock, and a
slipped L3 means a reissue. The 10-22 signing also carried gortyn/7.5's allowances (A
`touch-odin-dev-github-finite-1`, B `touch-mac-dev-github-finite-2`) and dropped the spent
`touch-mac-dev-github-finite-1`. The 10-15 signing dropped `touch-mac-dev-sshsig-expiring-1`
(expired 2026-10-06).

## How each ran

**Tools.** `mesh-root` built from main `b63e7072` (sha256 `1a7dcf9c…`), pinned in both compose
scripts with the installed snapshot, the installed grant set and the base manifest; the verify
examples from the same build. The 10-22 compose reused the pinned binary.

**2026-10-15 (e30).** A first compose at 21:31:35Z built (a) with `mesh-root allowance new`,
which always mints `human_in_loop`; the request was abandoned before any phone import
(`e30/aborted-hitl/`) and (a) was hand-built standing. Compose t0 **21:38:43Z** (N `1792100323`)
· signed `issued_at` 21:43:01Z · mac-dev file drop 21:44:09.826Z · fsn1's agora took epoch 30 by
the coordinator's publish 21:44:17Z, its boot file refreshed 21:48:25Z · odin-dev and mjolnir
installed by the operator's lines, hashes equal to the verified artifacts.

**2026-10-22 (e31).** Composed on the operator's go-ahead at **20:07:27Z** (N `1792699647`),
which started (c)/(d)'s 7-day clock. A dry run of the same script against a scratch directory had
reconciled the counts first (8 − 1 dropped = 7 carried, + 4 = 11). Phone import 20:09 · the
operator confirmed the production root · signed `issued_at` 20:12:09Z · offline verify 20:12:28Z ·
installs: mac-dev 20:12:58Z, odin-dev 20:13:04Z, mjolnir 20:13:18Z, fsn1's boot file 20:13:33Z.

## The approval, and what checked it

The expected diff was written before each import (`e31/expected-diff-31.md`). On 10-22 the
phone's five screens (`e31/phone/`) read: baseline epoch 30, 5 members, "will sign epoch 31";
membership and relay ceiling unchanged; `Grant set: seq 12 → 13`; revoked (1)
`touch-mac-dev-github-finite-1`; newly authorized (4) with every field equal to the manifest
((c)'s requester mjolnir, key `17bk…vVw`, user `dustin`, odin-dev's 3 host keys, 7 days; (d)'s
dialer mjolnir); 7 unchanged; the button "Approve & sign epoch 31 · grant set seq 13 — 4 added, 1
REVOKED". A's and B's cards say "(today: Touch ID at this seat)": for B that is true; for A the
operator accepted the copy as stale before the import (odin's factor is the YubiKey 39070350;
the phone build predates phase-7's `GrantDiff.swift`).

Offline, before any install (`offline-verify-31.txt`): the snapshot verifies under the installed
trust anchor at production policy, epoch 31, the same 5 uuids; the grant set verifies at seq 13,
11 records, 0 unverifiable, fleet-wide; and every verified record equals the composed manifest
field for field (absent budgets normalized). The root the phone exported equals the installed
anchor (`9ed016be…`). Seq 12's set was checked the same way on 10-15 (`e30/verify-set-12.json`).

## Install and read-back

Per the runbook §6: copy beside, then `mv` inside `mesh/`; no restarts. On mjolnir the `.new`
files are created by `scp` inside `mesh\`, so they take its inherited entries, and the move stays
in that directory (`tools/fleet/test-mesh.md`: never move a mesh file in from elsewhere). Read
back on 10-22 (`e31/post-checks-e31.txt`):

- mac-dev: `mesh.snapshot_installed` epoch 31 at 20:13:03Z; `grant.set_installed` seq 13, 11
  records verified, revoked `[touch-mac-dev-github-finite-1]`, 20:13:03Z; no `grant.set_rejected`.
- odin-dev: epoch 31 from the coordinator at 20:13:03.9Z, before its own file landed; seq 13, 11
  records, 20:13:08Z; no `grant.set_rejected`.
- mjolnir: both files hash to the verified artifacts; `icacls` lists only `NT AUTHORITY\SYSTEM`
  and `MJOLNIR\Dustin`, inherited, on both files and on `mesh\`. Up and direct from mac-dev and
  odin-dev. Its own rows (read 20:23Z through the seat's test-client, `readback-e31-mjolnir.txt`):
  epoch 31 from the coordinator at 20:13:10Z; seq 13, 11 records verified, revoked
  `[touch-mac-dev-github-finite-1]`, by file at 20:13:20Z; `cert_not_after_unix 1795291929`; no
  `grant.set_rejected`.
- fsn1 (agora on main `d8bdf09d`): `snapshot_installed source=publish epoch=31 members=5` at
  20:13:03Z, the boot file reloaded "already current epoch=31".

The install script's first `icacls` call passed two paths, which Windows' `icacls` refuses
("Invalid parameter"); the install had already landed. The check was re-run read-only, one file
per call, and the script fixed.

## The positive control (mac-dev, armed)

One served sign through a brokered sandbox under the carried `ssh-signing-mac-dev-github-2`, per
the runbook §6.5.

- **10-22** (`e31/positive-control-e31.txt`): `grant.allowed{ssh-signing-mac-dev-github-2}`
  20:13:57.561Z, then `agent.request{outcome: served, user: git}`; GitHub authenticated; 0 denied
  or refused rows since the install bookmark.
- **10-15** (`e30/positive-control-e30*.txt`): the first run's `grant.allowed` at 21:48:48Z was
  followed 60 s later by `agent.request{refused, upstream_failed}` (the upstream agent did not
  answer), and the next key the client offered fell to `grant.denied{prompt_unavailable}` (an allowance; the
  sandbox may not ask). The second run, 21:51:16Z, was served. Both runs' summaries count 3
  refused rows because they share one bookmark: the three are the first run's.

## For L3, and after

- (c) and (d) expire **2026-10-29T20:07:27Z**: L3's arms that spend them must run before then.
- mac-dev's `serve_agent` is turned on for L3 and off after it, by the operator's ruling; (c)
  answers nothing while it is off.
- mjolnir moves to the head build at L3's start (the branch bundle of `8d58fade`, run
  `39847547447`).
