# gortyn/4 — the fleet-ops window: epoch 22 → 23, grant seq 4 → 5 (2026-09-21)

> The PRD's *fleet-ops window* row (§Milestones and gates — "not a milestone")
> and its terminal artifact, "Fleet-ops: the ceremony record". Run EARLY by the
> 2026-09-19 ruling (the week of 09-22, not the ~10-07 deadline), at home, by
> the operator with one session drafting the commands and reading the rows
> back. It is a record of what was OBSERVED; it carries no criteria and no
> verdict, and it is deliberately NOT an `M4.x.jsonl` — the evidence registry
> demands close-text anchors a window does not have. gortyn/4.6 lifts the leg
> block in `transcripts/M4-ops-sidecar.json` into `M4.6.jsonl` the way F1's
> rode `M3.4.jsonl`.
> Raw evidence: `transcripts/M4-ops-*` (58 files; the sidecar claims them).
> Runbook: `docs/prds/gortyn/phase-1-grant-ceremony-runbook.md`, amended in
> the same change with what this run found.

## What happened

| | before | after |
|---|---|---|
| membership epoch | 22 | **23** |
| grant set seq | 4 | **5** |
| members | 9 | 9 (9 carried identical on `endpoint_id` + capability key + uuid; 0 new; 0 dropped) |
| every cert `not_after` | 2026-10-14T17:40:17Z | **2026-10-21T18:29:20Z** (signing + 30 d) |
| standing records | 6 (lapsing 2026-10-24 / 2026-10-28) | 10, every window 2026-09-21T18:14:25Z → **2026-12-20T18:14:25Z** (90 d) |
| relay ceiling | fsn1 | fsn1 |
| `serve_agent` set | nowhere | nowhere — the new requester rows are INERT |
| posture | mac-dev `on`, others `off` | unchanged; no daemon restarted (mac-dev pid 95719 throughout) |

Timeline (UTC, one clock — mac-dev): compose t0 18:14:53 · phone signed
(`issued_at`) 18:29:20 · mac-dev `grant.set_installed` **t_end 18:33:17.413**
(18 min 24 s after t0) · odin-dev 18:34:21 · frigg 18:35:15 · fulla 18:35:16 ·
stopped seats' files 18:35:44 · fsn1 reload 18:36:21 · positive control
18:38:45. The coordinator carried epoch 23 to odin-dev, frigg and fulla at
18:33:19 (`source: coordinator`), two seconds after mac-dev's file drop and
before their own; their later snapshot drops were install-iff-greater no-ops.
The SET drop is the durable half everywhere.

Artifacts: `request-23.json` `325d1597…5184` · `snapshot-23.bin`
`48044048…b05e` · `grant-set-5.bin` `8dae2411…2197`
(`M4-ops-artifact-hashes.txt`); archived at `~/m24-artifacts/`.

## The ten records of seq 5

All `human_in_loop: false`; `refresh_interval_secs` null (no declared cadence).

**Six renewed.** Bindings byte-identical to seq 4's SIGNED bindings
(`M4-ops-offline-verify.txt`, against `M3.4-f1-verify-set-4.json`); only the
id and the window differ. The egress record's counted budget is a FRESH 500 —
a widening, visible on the phone as a revocation plus an addition.

| revoked (seq 4) | added (seq 5) | class · seat |
|---|---|---|
| `ssh-odin-dev-from-mac-dev` | `ssh-odin-dev-from-mac-dev-2` | ssh-admission · odin-dev |
| `ssh-frigg-from-mac-dev` | `ssh-frigg-from-mac-dev-2` | ssh-admission · frigg |
| `ssh-frigg-from-odin-dev` | `ssh-frigg-from-odin-dev-2` | ssh-admission · frigg |
| `ssh-fulla-from-mac-dev-odin-dev` | `ssh-fulla-from-mac-dev-odin-dev-2` | ssh-admission · fulla |
| `offload-hosted-fallback-mac-dev-2` | `offload-hosted-fallback-mac-dev-3` | inference-egress · mac-dev · 500 |
| `ssh-signing-mac-dev-github` | `ssh-signing-mac-dev-github-2` | ssh-signing · mac-dev · self-requester |

**Four forwarding records — the first.** `ssh-signing`, `kinds ["userauth"]`,
`users ["core"]`, `allow_self_requester false`, destination bound to frigg's
three host keys (`SHA256:YfTPjsN2…` ECDSA · `SHA256:c8SwJ6pd…` ED25519 ·
`SHA256:mSuKTEAn…` RSA — read on the box AND from mac-dev's pin store, equal).

| id | enforcing seat | requester | key | `use_count` | carries at 4.6 |
|---|---|---|---|---|---|
| `agent-fwd-odin-dev-from-mac-dev-counted` | odin-dev (K) | mac-dev (R) | `SHA256:o8lbKvpr…` `agent-fwd-counted-2026-09` | **20** | P4-57, and nothing else |
| `agent-fwd-odin-dev-from-mac-dev-control` | odin-dev | mac-dev | `SHA256:8hQEGLRn…` `agent-fwd-control-2026-09` | none | P4-57's control; G5; G6; the Checkpoint's scheduled N |
| `agent-fwd-odin-dev-from-mac-dev-demo` | odin-dev | mac-dev | `SHA256:yJtSN3eJ…` `agent-fwd-demo-2026-09` | **50** | P4-58 and its retakes |
| `agent-fwd-mac-dev-from-odin-dev` | mac-dev | odin-dev | `SHA256:d0AFOTw1…` (Bitwarden) | **100** | the odin-dev container dialing tier |

Why they are shaped this way — each is a decision this window made, with the
operator, that the kickoff did not carry:

- **One KEY per record.** `proxenos_grants::verify` consults matching
  candidates "uncounted first, then counted in `grant_id` order". A counted
  record and an uncounted control covering the same (requester, key, kind,
  user, destination) would send every request to the control and the budget
  would never spend — P4-57 un-exercisable, silently. The key is the cheapest
  binding dimension that lets a request select its record.
- **N = 20.** P4-57 reads the spend from K's audit rows, so `use_count` IS the
  exercise's N: a reply lost after the verdict is still a counted served row
  at K, and the kickoff's "margin for lost replies" is not needed for the
  criterion. 1–3 cannot tell a counter from a one-shot or show an off-by-one;
  ≥ 100 adds rows and no information; at the measured warm sign (~1 ms on the
  rig) and fleet RTT (4–6 ms direct, ~300 ms relayed) twenty signs finish
  inside ten seconds. No spare counted record: a leg botched after exhaustion
  costs one ceremony.
- **The demo's record is its own** (PRD §Increments and gates), counted at 50
  per decision 12's guidance: one userauth sign per `ssh` connection, so fifty
  takes — bounded, not exhaustible by rehearsal.
- **A second key-holding seat.** A dialing seat whose target is itself never
  dials, so the odin-dev container tier (the Evidence plan's tier statement;
  the Checkpoint's "both dialing tiers") cannot use K = odin-dev. The record at
  seat mac-dev names odin-dev, is COUNTED because mac-dev's upstream is
  Bitwarden (decision 12), and never feeds G5. This reads past the kickoff;
  the operator ruled it in at the plan review.
- **90 days on everything.** For the forwarding records it is the 09-19
  ruling. For the six it is the smallest class ceiling, which gives the fleet
  ONE renewal date; a record can be narrowed or omitted in place at any later
  ceremony and never widened, so mint wide and cut after 4.6 closes. Every
  added card carried the phone's LONG-LIVED badge; expected.

P4-55's non-requester assertion stays possible: at seat odin-dev the only
named requester is mac-dev, so frigg, fulla, mac, odin and mjolnir are all
members that are not requesters.

## What the seats oblige, done

- **K holds the keys.** Three passphrase-less ed25519 keys generated ON
  odin-dev (`~/.ssh/agent-fwd-{counted,control,demo}-2026-09`, 0600) and
  loaded into its stock agent at `/run/user/1000/ssh-agent.socket`, which was
  EMPTY. The private halves never left the box. K2
  (`agent-door-scratch-odin-2026-09`) is passphrase-protected — `ssh-add`
  prompted and loaded nothing — so it was left alone and a fresh control key
  minted. **A stock agent forgets its keys when it restarts: 4.6 re-adds
  them.**
- **T authorizes them.** frigg's sshd reads
  `.ssh/authorized_keys .ssh/authorized_keys.d/*`, so the four public keys
  went into a NEW file, `~core/.ssh/authorized_keys.d/proxenos-agent-forward`
  (`restrict,pty`, 0600, `ssh_home_t`), and neither `ignition` (thor's key)
  nor `authorized_keys` (odin-dev's dialer key) was touched — both hash the
  same before and after. The kickoff said "`ignition` gains a key"; the PRD
  says "T authorizes a key K's agent holds", and an in-place edit of the file
  holding the only other way in was the one step that could strand a box
  whose recovery is physical. Session A was held open across the write; a
  fresh session B from thor, then one login per new key from odin-dev through
  its agent, then the Bitwarden key from thor, each `Server accepts key` →
  `admitted-as core` (`M4-ops-frigg-authorized-file.txt`). The operator ran
  this step by hand: the session's tool policy refuses to write SSH keys to a
  remote host. **Remove the file's lines when gortyn/4.6 closes.**

## The approval, and what checked it

The phone rendered: baseline epoch 22 / 9 members → will sign 23; membership
and relay ceiling unchanged, 9 unchanged; seq 4 → 5; no declared refresh
cadence; complete for the whole fleet; **6 revoked, 10 added, no CHANGED
section, no NEW-user badge, no revoke-everything toggle**. Each forwarding
card carried a `requester` row naming the seat by the phone's own petname and
confirmation words (mac-dev ×3, odin-dev ×1). Eleven screenshots
(`M4-ops-phone-approval-01..11.png`, 50 % downscales; the originals' hashes
are in `M4-ops-artifact-hashes.txt`), their on-device OCR
(`-phone-approval-ocr.txt`) and a mechanical comparison against the manifest
(`-phone-approval-review.txt`): every id, budget, window and requester
present; all 20 fingerprints equal under homoglyph folding — the OCR's only
errors were O/0, l/I/1 and v/V — and each was then read by eye.

Three independent checks stood between the composer and any install:

1. **Before signing** — the manifest's key fingerprints against FRESH agent
   reads (odin-dev's agent; thor's Bitwarden), GitHub's three destinations
   against a fresh `api.github.com/meta`, frigg's three against the on-box
   read (`M4-ops-presign-check.txt`).
2. **After signing, offline** — `verify_snapshot` under `production` against
   the fleet's INSTALLED `root-pub.sec1` (`9ed016bec53df028`; the phone's
   exported copy is byte-identical): epoch 23, 9 admitted, 0 rejected.
   `verify_grant_set`: `verified true`, `seq 5`, `scope_device_uuid null`,
   `record_count 10`, `dropped_unverifiable 0`. The signed records equal the
   manifest in every field (`M4-ops-offline-verify.txt`).
3. **The operator's own** — `M4-ops-script-ops-fpcheck.txt`, run by the
   operator with the Bitwarden item's fingerprint typed by hand: 21 MATCH,
   0 MISMATCH (`M4-ops-fingerprints.txt`). It had been self-tested with a
   dummy value first; only the two typed-value lines mismatched.

## Install and read-back

Copy-beside + `mv`, snapshot then set, no restarts
(`M4-ops-install-<seat>.txt`, `M4-ops-{set,snapshot}-installed-<seat>.jsonl` —
each harvest starts one row early, so the seq-4 / epoch-22 row of the SAME
boot is inside the record and `revoked_grant_ids` is real, not a first-install
artifact).

| seat | build | `grant.set_installed` seq 5 | `records_verified` | `revoked_grant_ids` | epoch 23 via | `grant.set_rejected` |
|---|---|---|---|---|---|---|
| mac-dev (`on`) | `a2215e4` | 183040 · 18:33:17.413Z | 10 | the six | file 18:33:16.710Z | 0 |
| odin-dev | `a2215e4` | 24104 · 18:34:21.706Z | 10 | the six | coordinator 18:33:19.402Z | 0 |
| frigg | `ddd6922` | 3167 · 18:35:15.434Z | 10 | the six | coordinator 18:33:19.399Z | 0 |
| fulla | `ddd6922` | 1218 · 18:35:16.908Z | 10 | the six | coordinator 18:33:19.414Z | 0 |

Stopped seats (mac, odin, mjolnir): both files, hashes equal, read-back
deferred — no proxd runs there (`M4-ops-stopped-seats.txt`). fsn1: the boot
file only, `install -o proxenos -g proxenos -m 0600` + `systemctl reload`;
`SIGHUP: boot snapshot already current epoch=23`, `NRestarts=0`, the same pid,
active since 2026-08-10 (`M4-ops-fsn1-reload.txt`). agora and pub take no
grant set, by design. Tag 98 after: epoch 23, 9 members, one `not_after`
(`M4-ops-tag98-after-mac-dev.json`). Tag 99, the app's Grants pane on
mac-dev, read 18:55:21Z (`M4-ops-grants-pane-seq5-{summary,detail}.png`):
enforcement `on`, Sequence 5, signed 18:29:20Z, fleet-wide, no cadence, ten
records in signed order, every one "in window · ends in 89d", limits 100 /
uncounted / 20 / 50 / 500 / uncounted ×5, every binding decoded and equal to
the manifest. The phone backup was taken at 23 / 5 after convergence.

The read-backs on odin-dev, frigg and fulla rode `ssh <seat>.mesh` AFTER the
swap, so the renewed admission records were exercised by the act of reading
them.

**The positive control on the armed seat** (`M4-ops-positive-control.txt`). A
mis-composed signing record fails SILENTLY at `on` — the key is withheld from
the identities answer and nothing is denied — so the renewal of the GitHub
record was proved by use: a temporary brokered recipe (`--agent-brokering
--ssh github.com`), one AVF sandbox (`02b8f736`), `ssh-add -l` then
`ssh -T git@github.com`. Inside, the agent offered exactly K
(`identities_answered 1`, `identities_withheld 2`); GitHub answered "Hi
proxenos-systems/agent-door-scratch!"; rows 184634–184635 are
`grant.allowed{ssh-signing-mac-dev-github-2, advisory false, counted false}`
adjacent to `agent.request{served, sign_kind userauth, user git,
key_covered true, bound_by both, posture on}`. No `grant.denied` and no
unserved `agent.request` since the install. The recipe was removed afterwards.

## Findings

1. **Member-cert validity is a constant in the signer, and nothing else
   knows it.** `CeremonyEngine.defaultValiditySeconds` = 30 d, no UI, no
   composer flag, no seat-side ceiling. This window therefore moved the cert
   deadline by seven days, not to December; the kickoff's "a second window
   only if 4.6 slips past ~12-21" is true of the GRANTS only. **The next
   ceremony is due before 2026-10-14** (`not_after` − 7 d). Ruled with the
   operator to stay 30 d for now — `future/0130` has the reasoning and what
   the live-factor ADR inherits. It is not extra work: P4-56 needs an omission
   ceremony and a detach ceremony at 4.6, each re-minting every cert + 30 d;
   they are sequenced AFTER P4-57's leg (`future/0111`: no set install
   mid-leg).
2. **Renewal is omit + new id.** Under `--installed-grants` a later
   `expires_at` on a carried id is `WindowWiden`; the composer's carried-id
   count was 0 and "6 installed id(s) not carried forward". The ids of every
   standing record therefore change at each renewal, and the approval renders
   six unpaired revocations beside six additions (`future/0131`,
   `future/0100`).
3. **The ceremony runbook assumed an unarmed fleet.** §1 said "posture
   confirmed `off` everywhere" and §0 "install is inert by default"; mac-dev
   has been `on` since 2026-09-15, so an install there changes verdicts at
   once. Amended, with the positive control as a step.
4. **The ceremony tools do not build on `gortyn/phase-4`.**
   `spikes/iroh-mesh` fails at `src/m11.rs:402` and `:571` —
   `tokio::io::Join<RecvStream, SendStream>: proxenos_ipc::MeshStream` is not
   satisfied, a phase-4 trait change the spike did not follow, on a crate no
   CI lane builds. The four tools were built from `main` @ `b21ce132` (clean
   tree; `M4-ops-tools.txt`), where the composer, the manifest parser, the
   binding validator and `mint_compare` are byte-identical to the branch's and
   which is what the seats run. **Owed before 4.6's ceremonies**, or they are
   composed from `main` again.
5. **frigg and fulla still run `ddd6922` (0.25.0).** A file drop does not
   care, and frigg is only T at 4.6; their `grant.set_aging` rows render raw
   through that build's test-client.
6. **The approval surface, from the first renewal-shaped ceremony**
   (`future/0131`): iOS draws a soft-wrap dash INSIDE a wrapped fingerprint
   (`…7AFm–` / `AuY9M/KFk`) — a character that is not in the value, in the one
   field a human compares; the membership section says "a re-mint refreshing
   validity windows" and shows no date, so the approver never sees the
   `not_after` they are signing; sixteen cards in one scroll with no summary.
7. **The Grants pane's footer is still wrong on an armed seat.** "No
   enforcement point is wired in this build yet … nothing is refused on
   account of a grant today" renders directly under `Enforcement: on —
   verdicts are honoured`, on a build (`a2215e4`) whose signing and egress
   points do refuse; and the Grant column truncates ids to eight characters,
   so the four forwarding records all read `agent-fw`.
8. **`query-audit` prints a JSON ARRAY, not JSON lines**, and zsh does not
   word-split a `$TC` variable — two collection slips of this run, each caught
   by an empty read-back and re-run; the drops themselves were unaffected
   (`M4-ops-install-mac-dev.txt` keeps the failed attempt).

## For gortyn/4.6

- The windows end **2026-12-20T18:14:25Z**; the certs end
  **2026-10-21T18:29:20Z** and every 4.6 ceremony moves that.
- Re-add the three keys to odin-dev's agent if it restarted; review the
  requester rows with the arming runbook's §4a filter BEFORE `serve_agent` —
  it must list exactly the four records above, three at seat odin-dev and one
  at seat mac-dev.
- The counted record is for P4-57 and nothing else. Twenty uses, spent at the
  verdict; anything that signs with `agent-fwd-counted-2026-09` draws it down.
- Remove frigg's `proxenos-agent-forward` file and omit the forwarding records
  at the first ceremony after the close.
