# gortyn/5 — the fleet-ops window: epoch 26 → 27, grant seq 8 → 9 (2026-09-28)

> The PRD's P5-6 ("the grants, at the one ceremony", decisions 7–9) and its
> terminal artifact under §Evidence plan clause 4: a ceremony leaves no code,
> so this record and its transcripts are the only artifact. Run at the first of
> decision 8's two triggers (the build ready for evidence: 5.3 reviewed, #409
> green at `7d72e465`; the certs-only deadline was 2026-10-17), at home, the
> operator present with the phone, one session drafting the commands and
> reading the rows back. It is a record of what was OBSERVED; it carries no
> criteria and no verdict, and it is deliberately NOT an `M5.x.jsonl` — the
> leg block in `transcripts/M5-ops-sidecar.json` is lifted into `M5.4.jsonl`
> the way `M4-ops`'s rode `M4.6.jsonl`.
> Raw evidence: `transcripts/M5-ops-*` (50 payloads; the sidecar claims each by
> sha256). Runbook: `docs/prds/gortyn/phase-1-grant-ceremony-runbook.md`.

## What happened

| | before | after |
|---|---|---|
| membership epoch | 26 | **27** |
| grant set seq | 8 | **9** |
| members | 8 | 8 (8 carried identical, keys verbatim from the installed certs; 0 new; 0 dropped) |
| every cert `not_after` | 2026-10-24T21:03:51Z | **2026-10-28T21:31:19Z** (signing + 30 d) |
| records | 7 | 8: 4 admission renewals (omit + new id), 2 carried, 2 new signing records; 1 omitted |
| relay ceiling | fsn1 | fsn1 |
| posture | mac-dev `on`, others `off` | unchanged; no daemon restarted during the install |

Timeline (UTC; the metric on one clock — mac-dev's): the leg-A key authorized
on odin-dev 21:12:49 · the `.mesh` probe 21:17:57–21:18:10 · host keys read
live 21:18:24 · compose **t0 21:21:31** · phone signed (`issued_at`) 21:31:19 ·
offline verify 21:31:50 · mac-dev file drop 21:33:01.9 → `grant.set_installed`
**t_end 21:33:04.614** (11 min 34 s after t0) · fsn1 received epoch 27 by the
coordinator's publish 21:33:06.157 · odin-dev, frigg, fulla took it from the
coordinator 21:33:06.248 / .392 / .433 · seq 9 by file 21:33:19.193 /
21:33:23.259 / 21:33:23.713 · stopped seats 21:33:55 · positive control
21:34:50 · fsn1 reload 21:39:24 · phone backup at 27 / 9 · the two dialing
seats redeployed to the fielded head 21:59:54 (odin-dev) and 22:02:51
(mac-dev) · the positive control again on the new build 22:03:53.

Artifacts (`M5-ops-artifact-hashes.txt`): `request-27.json` `c6faf944…`
(off-repo) · `snapshot-27.bin` `236047e3…` · `grant-set-9.bin` `49df5d94…`
· `grants-seq9.json` `b406f137…`; archived at `~/m24-artifacts/`.

## The eight records of seq 9

All `human_in_loop: false`; `refresh_interval_secs` null. Built by
`M5-ops-script-build-seq9.txt` over the seq-8 manifest's BYTES (asserted equal
to the committed `hermes-demo-ceremony-grants-seq8.json`): rename four ids,
cut one record, append two; its checks assert everything but the id identical
on the renewals, windows included.

**Four renewed — the ids name the widening** (decision 7; the 2026-09-27
review's F5). Bindings AND windows byte-identical to seq 8
(2026-09-21T18:14:25Z → 2026-12-20T18:14:25Z, kept so the fleet keeps one
renewal date); only the id changes, and the id is the one field both signed
and rendered on every card.

| revoked (seq 8) | added (seq 9) | seat ← dialers | the widening takes effect |
|---|---|---|---|
| `ssh-odin-dev-from-mac-dev-2` | `ssh-odin-dev-from-mac-dev-incl-sandboxes-3` | odin-dev ← mac-dev | once mac-dev runs the phase-5 build (it is `on`) |
| `ssh-frigg-from-mac-dev-2` | `ssh-frigg-from-mac-dev-incl-sandboxes-3` | frigg ← mac-dev | same |
| `ssh-fulla-from-mac-dev-odin-dev-2` | `ssh-fulla-from-mac-dev-odin-dev-incl-sandboxes-3` | fulla ← mac-dev, odin-dev | mac-dev row as above; odin-dev row only while odin-dev is armed `on` |
| `ssh-frigg-from-odin-dev-2` | `ssh-frigg-from-odin-dev-incl-sandboxes-3` | frigg ← odin-dev | only while odin-dev is armed `on` |

The widened meaning, as the table handed to the approver stated it
(`M5-ops-review-table.txt`): from the phase-5 build on a dialer armed `on`,
each record also admits that dialer's sandboxes that declare the seat; the
target cannot tell them from the operator's host shell (decision 1), and a
dialer at `off`/`audit` cannot launch such a sandbox at all (decision 2).

**Carried byte-identical, same ids** ("2 grants unchanged" on the phone):
`offload-hosted-fallback-mac-dev-3`, `ssh-signing-mac-dev-github-2`.

**Omitted:** `ssh-signing-mac-dev-hermes-demo-1` — its demo sshd was deleted at
the Hermes close (2026-09-24).

**Two signing records — the first to serve a sandbox's fleet SSH** (decision 9).
Both `ssh-signing`, `allow_self_requester: true` (the local door asks as
`SelfSeat`), `kinds ["userauth"]`, `allow_unbound_destination: false`, window
2026-09-28T21:21:19Z → 2026-12-20T18:14:25Z (82.9 d, inside the 90-d ceiling;
the LONG-LIVED badge rendered, expected).

| id | seat | key | users | destination (host keys) |
|---|---|---|---|---|
| `ssh-signing-mac-dev-odin-dev-1` (leg A) | mac-dev | `SHA256:17bkgg4G…vVw` = `proxenos-sandbox-mac-dev-2026-09`, the DEDICATED key | `dustin` | odin-dev: `aG5eeFOr…` ECDSA · `H1ZFye5C…` ED25519 · `M/348Q+2…` RSA |
| `ssh-signing-odin-dev-frigg-1` (leg B) | odin-dev | `SHA256:0hhsMx64…cfYg` = odin-dev `~/.ssh/id_ed25519` | `core` | frigg: `YfTPjsN2…` ECDSA · `c8SwJ6pd…` ED25519 · `mSuKTEAn…` RSA |

Leg B's target is frigg (`core`), not fulla: frigg's passwordless sudo lets the
record read sshd's own acceptance line, and fulla is the macOS CI box. The
destinations were read LIVE on each target at 21:18:24Z and equal the DIALING
seat's pin store — mac-dev's for odin-dev, odin-dev's for frigg (and fulla,
leg B's refusal target) — and the recon's 2026-09-26 values
(`M5-ops-hostkeys-live.txt`; the builder asserts both).

## What the seats oblige, done

- **The dedicated key** (decision 9; the custody table's first two rows).
  Generated by the operator in mac-dev's Bitwarden vault
  (`proxenos-sandbox-mac-dev-2026-09`, ED25519, `SHA256:17bkgg4G…`); the
  private half is never on disk (`M5-ops-leg-a-key.pub` is the public half).
- **Its one authorization.** An operator-run script appended ONE line to
  `dustin@odin-dev`'s `~/.ssh/authorized_keys` — `restrict,pty` — after a
  backup (`authorized_keys.pre-5-ops-20260928T211249Z`), idempotent, asserting
  the fingerprint present exactly once (`M5-ops-script-authorize-leg-a-key.txt`,
  `M5-ops-authorize-leg-a-key.txt`). Checked from the host through the mesh
  door with `IdentitiesOnly` on that key: "Server accepts key", `REMOTE_OK odin
  dustin` (`M5-ops-verify-leg-a-key.txt`).
- **Leg B's key** needs no target write: `0hhsMx64…` was already authorized at
  frigg `core` and fulla `proxenos` (recon, 2026-09-26).

## The `.mesh` probe (the 2026-09-27 review's F1)

Before any seat ran 5.1's rule, a read-only probe on all four seats
(`M5-ops-script-mesh-probe-{sql,py}.txt`; `sqlite3 -readonly`, or python's
`mode=ro` on odin-dev, which has no `sqlite3`) matched the BYTES of `.mesh`
inside the recipe descriptors and the `NetworkPolicy` grant payloads
(`instr(blob, CAST('.mesh' AS BLOB))`), with a text-level match beside it and
`github.com` as the positive control:

| seat | recipes | `.mesh` (bytes / text) | control | `NetworkPolicy` rows (active) | `.mesh` |
|---|---|---|---|---|---|
| mac-dev | 6 | 0 / 0 | 6 | 69 (0) | 0 |
| odin-dev | 3 | 0 / 0 | 3 | 6 (0) | 0 |
| frigg | 3 | 0 / 0 | 3 | 0 | 0 |
| fulla | 3 | 0 / 0 | 3 | 0 | 0 |

No legacy row, so nothing to repair. The control fired on every recipe set;
on frigg and fulla it cannot fire on `NetworkPolicy` (no rows exist there).

## The approval, and what checked it

The phone rendered (`M5-ops-phone-approval-01..06.jpg`, 50 % JPEG downscales;
the originals' hashes in `M5-ops-artifact-hashes.txt`): baseline epoch 26 / 8
members → will sign 27; membership and relay ceiling unchanged, 8 unchanged;
seq 8 → 9; no declared refresh cadence; complete for the whole fleet;
**5 revoked, 6 added, "2 grants unchanged", no CHANGED section**; the button
"Approve & sign epoch 27 · grant set seq 9 — 6 added, 5 REVOKED". Every id,
seat, dialer, key, user, window and destination was read against the table
before signing. The screenshots miss one line: the tail of the
`ssh-odin-dev-from-mac-dev-incl-sandboxes-3` card (`target service: ssh`) fell
between screens 4 and 5; the check below covers it.

Two independent checks stood between the composer and any install:

1. **Before signing** — the root fingerprint (`9ed016bec53df028`) and the
   baseline line; the destinations read live and cross-checked against the
   dialing seats' pins; the table (`M5-ops-review-table.txt`).
2. **After signing, offline** (`M5-ops-offline-verify.txt`) —
   `verify_snapshot` under `production` against the installed root: epoch 27,
   8 admitted, every confirmation word as the phone showed.
   `verify_grant_set`: `verified true`, `seq 9`, `scope_device_uuid null`,
   `record_count 8`, `dropped_unverifiable 0`, `dropped_duplicate_ids []`; the
   8 per-member reads byte-identical. The signed records equal the manifest in
   every field **once list fields compare as sets** — the signed form stores
   `dest_hostkey_fingerprints` sorted (Finding 1); the transcript keeps the
   first, order-sensitive comparison's "MISMATCH — STOP" and the checker
   defect it then exposed (the offload record's `use_count` stripped from one
   side only), each corrected in place.

## Install and read-back

Copy-beside + `mv`, snapshot then set, no restarts
(`M5-ops-install-<seat>.txt`; read-backs `M5-ops-readback-<seat>.txt`, the
newest TWO rows of each kind, so the seq-8 / epoch-26 row of the same boot is
inside the record and `revoked_grant_ids` is real).

| seat | build | `grant.set_installed` seq 9 | `records_verified` | `revoked_grant_ids` | epoch 27 via | `grant.set_rejected` |
|---|---|---|---|---|---|---|
| mac-dev (`on`) | `cdd25b1` | 386181 · 21:33:04.614Z | 8 | the five | file 21:33:04.613Z | 0 |
| odin-dev | `cdd25b1` | 31319 · 21:33:19.193Z | 8 | the five | coordinator 21:33:06.248Z | 0 |
| frigg | `cdd25b1` | 4747 · 21:33:23.259Z | 8 | the five | coordinator 21:33:06.392Z | 0 |
| fulla | `cdd25b1` | 2126 · 21:33:23.713Z | 8 | the five | coordinator 21:33:06.433Z | 0 |

Every seat's `grant.set_aging` reads `cert_not_after_unix 1793223079`
(2026-10-28T21:31:19Z). Stopped seats (mac on thor, mjolnir): both files,
hashes equal, read-back deferred (`M5-ops-install-stopped.txt`). fsn1: the
boot file only — `snapshot_installed source=publish epoch=27` at
21:33:06.157, then `SIGHUP: boot snapshot already current epoch=27`,
`NRestarts=0`, the same pid (`M5-ops-install-fsn1.txt`; operator-run: this
session's permissions refuse writes to fsn1). The phone backup was taken at
27 / 9 after convergence.

**The positive control on the armed seat**, twice (`M5-ops-positive-control-*`;
a mis-composed signing record fails SILENTLY at `on`): a temporary brokered
recipe (`--agent-brokering --ssh github.com`), one AVF sandbox, `ssh-add -l`
then `ssh -T git@github.com` ("Hi proxenos-systems/agent-door-scratch!"), the
recipe removed after.

| build | sandbox | `grant.allowed{ssh-signing-mac-dev-github-2, advisory false}` | served sign (`user git`, `bound_by both`) | denials since the install |
|---|---|---|---|---|
| `cdd25b1` (main 0.27.2) | `b5213bd9` | 387851 | 387852 | 0 |
| `7d72e46` (the fielded head) | `b2b20814` | 389560 | 389561 | 0 |

## The fielding that followed

The two DIALING seats moved to the fielded head's build, one branch-bundles run
(`36487631890`, head `7d72e465`, all five jobs green) for both
(`M5-ops-redeploy-{odin-dev,mac-dev}.txt`): odin-dev `proxd-7d72e46`
(`65c217ac…`, installed 21:59:54Z, posture `off`, epoch 27), mac-dev
`proxd-7d72e46` (`9ea2a245…`, installed 22:02:51Z, `Identifier=proxd`, Team
`9ZFZ9363G2`, posture `on`, the macOS guest image `65ead22c…` unpacked). The
Local Network prompt was answered on mac-dev; a host `ssh odin-dev true` then
took 0.2 s (direct, not relay-only). The targets and fsn1 stay on main's
0.27.2 (`cdd25b1`/`cdd25b1a`): their `serve_ssh` and admission paths are
unchanged. `lkg` stays unpromoted on both (odin-dev `595e12f`, mac-dev
`5de83ef7`). Both report `0.27.2`; cite by commit.

## Findings

1. **The signed set sorts `dest_hostkey_fingerprints`.** The builder emitted
   ssh-keygen order (ECDSA, ED25519, RSA); the grant set and the phone carry
   the lexicographic order. Harmless — it is a set — but a field-by-field
   comparison must compare list fields as sets, and the next builder should
   emit sorted lists so the manifest is byte-comparable.
2. **At `on`, every brokered sandbox sees every COVERED key.** The GitHub
   control's `ssh-add -l` lists the dedicated key beside the GitHub key; leg
   A's `root@` case shows the guest offering both to odin-dev in turn. The
   authority is unchanged — the sign is judged against the record's user and
   destination (a verified session-bind), and a sandbox that did not declare
   odin-dev cannot reach it — but (a) the guest offers each covered public key
   to every server it dials, and (b) at five or more covered keys a stock
   `MaxAuthTries 6` refuses guests that do not set `IdentitiesOnly`. The door
   already holds the destination when ssh asks for identities during
   authentication (the session-bind row precedes the identities row: 387847 →
   387849), so a destination-aware identities answer is possible; it would
   amend the normative coverage filter, so it is filed at the close, not
   built here. It also means the PRD's custody row ("declaring sandboxes …
   through the brokered socket") is narrower than the fact: every brokered
   sandbox on mac-dev can ASK; only a sign bound to odin-dev's host key for
   `dustin` is served.
3. **`query-audit`'s 10 000-row page.** The server answers oldest-first and
   caps a page at 10 000 rows, so an unfiltered query (the first positive
   control's `since`) and a high-volume kind (mac-dev's `session.opened`, the
   first leg-A bookmark) read a months-old tail. Both were caught by an empty
   or stale read and re-read from a recent floor (the newest
   `grant.set_installed` / `grant.posture_resolved` row); the transcripts keep
   the wrong read beside the correction. zsh's no-split of `$T` bit once more
   (M4-ops finding 8).
4. **Updating a seat over the mesh drops the session that carries the
   update.** odin-dev's `selfhost update` ran over `ssh odin-dev`, i.e. through
   the proxd it replaced; the swap restarted it and cut the session. The swap
   had completed (`current` moved, the service active, 0 restarts,
   `test-client` moved with it); only the update's own tail was lost. Run the
   next one detached (`systemd-run --user` or `nohup`).
5. **The certs moved four days.** 30 d is the phone's constant
   (`future/0130`): the certs now lapse 2026-10-28T21:31:19Z, so the next
   certs-only ceremony is owed by **2026-10-21**. The standing records all end
   2026-12-20T18:14:25Z.
6. **The approval surface** (`future/0131`'s family): a non-whole-day window
   renders as raw seconds (`(7159986 s)`) where a whole-day one reads
   `(90 days)`; the soft-wrap dash still lands INSIDE wrapped fingerprints
   (`…Fw-GKcgcfYg`, `…AFm-AuY9M/KFk`), as at M4-ops (finding 6).

## For gortyn/5.4

- Both dialing seats run `7d72e46` (run `36487631890`); mac-dev `on`, odin-dev
  `off` until leg B arms it. The targets need nothing new.
- Leg A's record is `ssh-signing-mac-dev-odin-dev-1` (key `17bkgg4G…`, user
  `dustin`); leg B's is `ssh-signing-odin-dev-frigg-1` (key `0hhsMx64…`, user
  `core`). At `on` on odin-dev nothing else signs through its door; its
  backends are all local, so the window refuses no inference.
- The renewals under their `-incl-sandboxes-3` ids take effect for sandboxes
  exactly as the table says; the odin-dev rows only while it is armed.
