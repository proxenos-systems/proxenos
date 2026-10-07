# gortyn/6 — the fleet-ops window: epoch 28 → 29, grant seq 10 → 11 (2026-10-06)

> The PRD's P6-25 ("the fleet-ops window": the rebuilt phone app first, the factor, a demo recipe
> with axis `prompt`, the first allowances by `allowance new`, the certs-only re-mint riding along)
> and its terminal artifact under §Evidence plan clause 4: a ceremony leaves no code, so this record
> and its transcripts are the only artifact. Run on the morning of the flagship, at home, the
> operator present with the phone and at mac-dev, one session drafting the commands and reading the
> rows back. It is a record of what was OBSERVED; it carries no criteria and no verdict, and it is
> deliberately NOT an `M6.x.jsonl`. The flagship that spent these records is
> [`M6.5-real-fleet.md`](M6.5-real-fleet.md); its positive control (`pc-1`) doubles as this
> window's, and its packed transcript is `transcripts/M6.5/attempts/pc-1.json`.
> Raw evidence: `transcripts/M6-ops/ceremony/` (29 files; the artifact hashes below). The day's
> rulings and times: `transcripts/M6.5/day/rulings.md`. Runbook:
> `docs/prds/gortyn/phase-1-grant-ceremony-runbook.md`.

## What happened

| | before | after |
|---|---|---|
| membership epoch | 28 | **29** |
| grant set seq | 10 | **11** |
| members | 5 | 5 (all carried, keys verbatim from the installed certs; 0 new; 0 dropped) |
| every cert `not_after` | 2026-10-30T18:46:28Z | **2026-11-05T18:15:22Z** (signing + 30 d) |
| records | 4 | 7: the 4 carried byte-identical, 3 new allowances; 0 revoked |
| relay ceiling | fsn1 | fsn1 |
| daemons | mac-dev proxd `106b22a`, pid 98508 | the same pid; no daemon restarted during the install |

Sources: the compose log (`compose-29-build.log`), the offline verify (`offline-verify-29.txt`),
the read-backs (`post-checks-e29.txt`, `readback-mac-dev.json`), the mac-dev install
(`install-29-mac-dev.txt`). The old `not_after` is seq 10's `grant.set_aging`
`cert_not_after_unix 1793385988`; the new one is `1793902522`, on both running seats.

Timeline (UTC; PDT = UTC − 7 for the operator's lines in `rulings.md`): the phone app updated from
`106b22ac` 17:53 ("The app is updated to the correct version.") and reported ready 18:00 ·
**N** 18:09:32 (`N.txt` `1791310172`; `compose-29-n.log`) · `T_6` chosen by the operator 18:10
(16:00 PDT, `T6.txt` `1791327600`) · compose **t0 18:10:20** · phone import 18:12 (the
screenshots' status bar reads 11:12) · phone signed (`issued_at_unix 1791310522`) **18:15:22** ·
offline verify 18:15:57 · mac-dev file drop 18:16:38.189 → `grant.set_installed`
**t_end 18:16:42.512** (6 min 22 s after t0) · odin-dev took epoch 29 by file 18:16:39.083 and seq
11 at 18:16:44.084 · fsn1 received epoch 29 by the coordinator's publish 18:16:39.942 · mjolnir's
files 18:16:40–:42 · post-checks 18:17:10 · fsn1 reload (operator-run) 18:17:53 · positive
control 18:18:21–18:18:36.

Artifacts (`offline-verify-29.txt`, `compose-29-build.log`; all committed under
`ceremony/` or `ceremony/artifacts/`): `request-29.json` `36cd96c9…8776ab` (ceremony id
`6a2af4a2-3749-463c-830b-51469b11a589`, version 5, `installed_epoch` 28) · `snapshot-29.bin`
`6887ef68…b6f0ca73` · `grant-set-11.bin` `74c53a8b…c60a3ceb` · `grants-seq11.json`
`48a2f769…bddb155` · the shared root `root-pub.sec1.shared` `9ed016be…f0cf7b8c`, byte-equal to
mac-dev's installed trust anchor. Composed from snapshot-28 `5ddd0793…` and set-10 `db62cb25…`
by `mesh-root` `29f800f8…` built at `106b22ac` (`compose-29.sh` pins all four and aborts on a
mismatch; `build-tools.txt` in `transcripts/M6.5/`).

## The seven records of seq 11

Built by `compose-29.sh build`: three `allowance new` runs over the seq-10 manifest, then
`compose-request --grants … replace` (`compose-29-build.log`). The compose asserts the four
seq-10 records carried unchanged, list fields compared as sets ("carried: identical (4)"), and
checks each through `mint_compare` (narrow-only; an unchanged record passes).

**Carried byte-identical, same ids** ("4 grants unchanged" on the phone):
`ssh-odin-dev-from-mac-dev-incl-sandboxes-3`, `offload-hosted-fallback-mac-dev-3`,
`ssh-signing-mac-dev-github-2`, `ssh-signing-mac-dev-odin-dev-1`. All `human_in_loop: false`; all
end 2026-12-20T18:14:25Z.

**Revoked:** none (`revoked_grant_ids []` on both running seats).

**Three allowances — the first ones, composed by `allowance new`** (P6-25; PRD decision 3).
All `ssh-signing`, seat mac-dev `47a22b92`, subject `656beaca`, `allow_self_requester: true` with
no peer requesters (the local door asks as `SelfSeat`), `any_user` / `any_destination` /
`allow_unbound_destination` false, `not_before` = N (2026-10-06T18:09:32Z):

| id | key | kinds | user · destination | budget | ends |
|---|---|---|---|---|---|
| `touch-mac-dev-github-finite-1` (K_F) | `SHA256:LVaTK/Hz…OB12U` | `userauth` | `git` · GitHub's 3 host keys | **4 uses** | 2026-12-20T18:14:25Z |
| `touch-mac-dev-github-unlimited-1` (K_U) | `SHA256:8bDH0KK2…JsVY` | `sshsig`, `userauth` | `git` · the same 3; SSHSIG namespace `git`, no destination | unlimited | 2026-12-20T18:14:25Z |
| `touch-mac-dev-sshsig-expiring-1` (K_X) | `SHA256:bPpsAfqO…DvCc` | `sshsig` | — · namespace `git` only | **1 use** | **2026-10-06T23:00:00Z** = `T_6` |

GitHub's host keys: `SHA256:+DiY3wvv…OqU`, `p2QAMXNI…UfQM`, `uNiVztks…tD2s` (`compose-29.sh`,
sorted; the M5 record's finding 1). The long windows end with the standing records (the compose
aborts past 90 d); K_X's ends at `T_6`, the hour the operator picked at compose to be at the Mac
(the flagship's arm 6). Each ask under K_F or K_X spends a use, answered or not; K_U's are not
capped (PRD decision 3, the cards below).

## What the seats oblige, done

- **The factor.** mac-dev's Touch ID factor was enrolled at gortyn/6.1 S2 (2026-10-05,
  `results/M6.1.jsonl`) and carried, not re-enrolled: `selfhost update` to `106b22a` reported
  "approval : helper present (builds/106b22a/proxenos-approval), factor enrolled"
  (`transcripts/M6.5/install-mac-dev.txt`, 2026-10-05T23:31Z), and every factor-bearing row of the
  day's audit span (34) names the one key `sha256:8e9aaa0c…e8e21149`
  (`transcripts/M6.5/audit-span-mac-dev.jsonl`).
- **The three keys.** Public halves in `transcripts/M6.5/keys/` (`proxenos-touch-finite-`,
  `-push-` and `-expiring-mac-dev-2026-10`); the private halves are held by the operator's agent
  (the day's 10:48 PDT check listed 7 keys there, `rulings.md`).
- **GitHub's side.** K_F and K_U are write deploy keys on `proxenos-systems/agent-door-scratch`;
  K_X has none; github-2's key `SHA256:d0AFOTw1…` was re-added READ-ONLY. Set up by the operator
  before the window and not transcribed here; the flagship's arm 2 (a served K_F push) and arm 9's
  read-only negative (a push through github-2, refused by GitHub) show both sides
  ([`M6.5-real-fleet.md`](M6.5-real-fleet.md)).
- **The demo recipes** `touch-flagship` (`agent_approval: prompt`) and `touch-flagship-deny` were
  registered at 2026-10-06T01:06:41Z (`transcripts/M6.5/recipes/register.txt`).

## The approval, and what checked it

The phone app was installed FIRST, from `106b22ac` (`rulings.md` 10:53 and 11:00 PDT), so the
cards render the allowance copy, which the expected diff made a stop condition: a card reading
"Requires a live human decision per use — no channel exists yet" meant an old build
(`expected-diff-29.md`, written before the import).

The phone rendered (`phone/request-29-{1..4}.png`, status bar kept, 50 % scale; reviewed line by
line in `phone/review-29.txt`, verdict **MATCH**): baseline epoch 28, 5 members → will sign 29;
membership and relay ceiling unchanged ("a re-mint refreshing validity windows"), 5 unchanged; seq
10 → 11; no declared refresh cadence; complete for the whole fleet; **"Newly authorized (3)"**, no
REVOKED, CHANGED or REISSUED section, "4 grants unchanged"; the button "Approve & sign epoch 29 ·
grant set seq 11 — 3 added". Every card carried the new allowance copy ("An allowance: each use
needs a user-verified human approval (today: Touch ID at this seat) …"); the two counted ones add
"each ask spends a use, answered or not"; K_U's reads "Unbounded — asks are not capped;
unanswered asks slow down". The fingerprints render in fixed-width groups of four with no
layout-inserted dash. The screenshots do not show the root fingerprint or the certs' `not_after`;
the checks below cover both.

Two independent checks stood between the composer and any install:

1. **Before signing** — the expected diff (`expected-diff-29.md`: the production root
   `9ed016be c53df028`, not the iPad's `145240df…`; the baseline; every id, key, kind, user,
   destination, budget and window), against which the screenshots were read.
2. **After signing, offline** (`offline-verify-29.txt`, 18:15:57Z, before any install) —
   `verify_snapshot` under `production` against the installed trust anchor (the shared root file
   byte-equal to it): epoch 29, 5 admitted, `verified true`, the confirmation words the e28
   reference lists. `verify_grant_set` for mac-dev and for odin-dev: `verified true`, `seq 11`,
   `scope_device_uuid null`, `record_count 7`, `dropped_unverifiable 0`,
   `dropped_duplicate_ids []`. The manifest against the signed set, every field, list fields as
   sets: **IDENTICAL (7 records)**. `verify-set-11.json` keeps the signed set's JSON.

## Install and read-back

Copy-beside + `mv`, snapshot then set, no restarts (`install-29.sh`; `install-29-<seat>.txt`).
The read-backs (`post-checks-e29.txt`, the newest TWO rows of each kind so the seq-10 / epoch-28
row is inside the record; `readback-mac-dev.json`, every mac-dev row from the install bookmark
`1266047` to 18:16:54Z):

| seat | `mesh.snapshot_installed` epoch 29 | `grant.set_installed` seq 11 | `records_verified` | `revoked_grant_ids` | `grant.set_rejected` |
|---|---|---|---|---|---|
| mac-dev (`on`) | 1266276 · 18:16:40.191Z · `coordinator` | 1266277 · 18:16:42.512Z | 7 | `[]` | 0 |
| odin-dev | 60571 · 18:16:39.083Z · `file` | 60576 · 18:16:44.084Z | 7 | `[]` | 0 |

Both seats' `grant.set_aging` read `cert_not_after_unix 1793902522`, `effective_ceiling_secs
7776000` (90 d, `ceiling_source local`); `fleet status` on both reads `installed_epoch 29`, 5
members, one `not_after` (2026-11-05T18:15:22Z), and each sees the other `up/direct`. A host
`ssh odin-dev` from mac-dev answered at 18:17:13Z. mac-dev's daemon kept pid 98508 through the
drop. mac-dev's own file landed at 18:16:38.213Z; its install row reads `source=coordinator`,
2.0 s later (M5-ops' mac-dev row read `file`).

- **mjolnir:** files only. It ran no proxd (the install step queried `Get-Process proxd` and
  printed none; `rulings.md` 18:16Z: "no proxd process, no service; scheduled task
  proxenos-e2e-72 Ready (not running)"); both files' hashes equal the artifacts
  (`install-29-mjolnir.txt`). Its read-back waits for its next start.
- **fsn1:** the boot file only, operator-run (this session's permissions refuse writes to fsn1):
  `snapshot_installed source=publish epoch=29 members=5` at 18:16:39.942Z, then at the reload
  `SIGHUP: boot snapshot already current epoch=29` and `epoch floors cleared forgotten=1`;
  `active`, `NRestarts=0`, the same process (`install-29-fsn1.txt`).
- **Not installed separately:** `pub` (`e1f22cd0`), fsn1's publishing identity (the operator,
  close S2): fsn1's boot file covers it, so `install-29.sh` has no step for it. The retired `mac`
  seat's directory is retained as-is (the script's header).

## The positive control

A mis-composed signing record fails SILENTLY at `on`, so the armed seat was checked at once
(`pc-1`, `transcripts/M6.5/attempts/pc-1.json`; graded PASS by the day's checker and by
`tools/gortyn-m65`): one AVF sandbox (`9ee4d4b1`, recipe `touch-flagship`), 18:18:21–18:18:36Z.

- `ssh -T` through the read-only fetch alias: "Hi proxenos-systems/agent-door-scratch!" under
  `ssh-signing-mac-dev-github-2` — `grant.allowed` 1266855 (18:18:35.709Z, `counted false`, no
  approval fields), a served `userauth` SIGN 1266856; no sheet.
- `ssh-add -l` in the guest listed 5 of the agent's 7 keys (`answered=5 withheld=2`): the two
  standing keys (`17bkgg4G…`, `d0AFOTw1…`), then the three allowance keys, each with the comment
  "proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal" (`ssh-add.txt`):
  the tiers and the pointer, as built (P6-22).
- One terminal `sandbox.destroyed`; no inference-egress row; no orphan row.

## Findings

1. **A mixed-kind card reads as if signing had destinations, and "1 uses"** (`phone/review-29.txt`
   observations 1 and 2; `request-29-3.png`, `-4.png`). K_U's card lists `kind: sshsig` and
   `kind: userauth`, then three `destination:` lines, then `sshsig namespace: git`: the
   destinations bind only the logins. K_X's budget reads "1 uses — spent per ATTEMPT, not per
   request". Neither changes what was signed; filed as
   [`future/0209`](../../../future/0209-a-mixed-kind-grant-card-reads-as-if-signing-had-destinations.md).
2. **The raw-seconds window, again** (`future/0131`'s family): the long windows read
   `(6480293 s)` and K_X's `(17428 s)` where a whole-day window reads `(90 days)`, as at M4.6 and
   M5-ops. The expected diff predicted it. The fingerprint dash of those records did NOT
   recur: gortyn/6.3's fixed-width groups shipped. Recorded in `0131`'s note.
3. **mac-dev took epoch 29 from the coordinator, not from its own file.** Its file landed first
   (18:16:38.213Z) and its row reads `source=coordinator` at 18:16:40.191Z, after odin-dev's file
   install (18:16:39.083Z) and fsn1's publish (18:16:39.942Z); its grant set installed at
   18:16:42.512Z. The outcome is the same epoch; the record states the order, not a cause.
4. **The post-check's `mesh.peer_removed` step reads only lengths.** `post-checks.sh` meant to name
   the detached uuids, but `query-audit` prints that kind as `{"raw_payload_bytes": 68}` (the newest
   rows are the 2026-09-30 trim's, as expected for an unchanged membership). The same gap as
   [`future/0207`](../../../future/0207-query-audit-shows-route-decided-and-capability-checked-as-a-length.md),
   a third kind.
5. **The certs moved six days.** They now lapse 2026-11-05T18:15:22Z (30 d is the phone's
   constant, `future/0130`); by the M5 record's one-week margin the next certs-only ceremony is
   owed by **2026-10-29**. The standing records and K_F / K_U end 2026-12-20T18:14:25Z.

## For the flagship, and after the close

- The flagship ran on mac-dev at `on` on `106b22a`, against these seven records: K_F's four uses,
  K_U unlimited, K_X expiring at `T_6` (arm 6). Its record is
  [`M6.5-real-fleet.md`](M6.5-real-fleet.md).
- Owed after the close (the close plan): remove K_F's deploy key (operator-run, checking its
  title first) and delete the K_F and K_X items from the agent's vault. Both records stay in seq 11, inert (K_F spent, K_X expired), and are omitted at
  the next ceremony. K_U stays for demos until 2026-12-20.
- mjolnir's read-back is owed at its next proxd start (its bring-up is a separate job).
