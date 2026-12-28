# gortyn/1.1 — the grant ceremony (runbook)

How a signed grant set gets from an operator's intent to every seat's disk:
compose on the Mac, approve and sign on the phone, verify OFFLINE, then a
per-seat file drop the standing pollers pick up — **no binary swaps, no
restarts, no flag-day**. The third runbook of the plane, riding the other
two: the
[transition runbook](phase-1-transition-ceremony-runbook.md) built the
UUID fleet this one names, and the
[arming runbook](phase-1-grant-arming-runbook.md) owns everything AFTER
install — composing the *content* right (§2 there: the `endpoint_host`
triple, `use_count` sizing), the REQUIRED audit-mode soak, arming, and the
four rollback tiers.

Companion tools: `spikes/iroh-mesh/examples/verify_grant_set.rs` (this
commit — the strict offline verify + full semantic read-back) beside the
standing `verify_snapshot`/`dump_members` pair.

## 0. Contract

- **A grant ceremony IS an ordinary membership ceremony** carrying a
  `replace` grant block: the phone re-mints every cert, signs the next
  epoch's snapshot AND the next seq's grant set in one Face-ID window, and
  exports both artifacts. Membership-only ceremonies stay expressible
  forever (`--grants-none` → `{"op":"none"}`: no set signed, the plane
  structurally untouched, `last_signed_seq` does not move). *As built
  (2026-09-21, the gortyn/4 fleet-ops window):* every re-minted cert's
  `not_after` is signing time + **30 days**, a constant in the signer with
  no UI and no composer flag (`future/0130`) — so EVERY ceremony is a
  validity refresh, no ceremony can ask for a longer one, and the approval
  screen shows no date for it (`future/0131`).
- **The signer owns the sequence.** The phone signs at its OWN
  `lastSignedSeq + 1`; the composer's `installed_seq` (and, post-restore,
  the operator's typed reconciliation value) only FLOOR it —
  refuse-never-skip-ahead, the epoch discipline on a second counter. A
  lying composer causes refusals, never adoption. On bare TOTAL LOSS
  (neither baseline nor anchor), independently verified operator records
  reconstruct BOTH lost signer-owned counters — last epoch and last grant
  seq — before the first save can re-arm the restore witness.
- **`records` is the COMPLETE desired standing set.** Revocation is by
  omission; a corrected set must carry every grant still wanted, not only
  the changed one. `records: []` is legal — fleet-wide revoke-everything —
  and gated on the phone's explicit acknowledgment toggle, including
  recovery when the phone can no longer enumerate the prior count.
- **You put the set on one seat; the seats hand it on.** From 0.32.0 a proxd
  seat that is online takes the newer member list, and then the newer grant
  set, from another seat by itself (`proxenos/keryx/1`), normally within
  seconds. No coordinator carries a grant set. A seat still needs the file at
  `[grants].set_path` when it runs an older build, when the set is scoped to
  that seat alone, or when it reaches no seat that has the set and gives it.
  agora and pub take no grant set (not proxd seats); fsn1 gets only the
  ordinary epoch boot-file refresh.
- **Install is inert by default.** Every seat ships `enforce = "off"`;
  installing a set changes no request handling anywhere until a seat is
  taken through the arming runbook. That is what makes this ceremony safe
  to run before any enforcement decision. *Amended 2026-09-21:* that holds
  for a seat at `off`. **On an ARMED seat the install changes verdicts at
  once** — mac-dev has been `on` since 2026-09-15 — and a mis-composed
  `ssh-signing` record fails SILENTLY there (the key is withheld from the
  identities answer; nothing is denied). An armed seat takes §6's positive
  control before the window closes. *Amended 2026-12-27:* two things need a
  grant at `off` too, and a new set changes them at once: SSH logins from
  other machines on a seat that serves ssh, and SSH signing for other machines.
- **Abort at any point before the phone signs is clean** (delete the
  request file; nothing distributed). After the phone signs, the set
  either installs or it doesn't — an uninstalled signed set is inert, and
  the phone's seq has still advanced (the signed-but-unpublished class;
  install-iff-greater never required contiguity).
- **Parameterization:** `$NEW_EPOCH` = the epoch the phone displays at
  sign (baseline + 1); `$SEQ` = the grant seq it displays (last-signed
  + 1). First grant ceremony ever: the phone has never grant-signed, so
  `$SEQ = 1` and the composer states the floor as `--no-installed-grants`.

## 1. Preconditions

- [ ] Tree at ≥ the commit adding this runbook; phone runs the Chunk-E
      build ON THE REAL DEVICE (`ios/mesh-cert-ffi/build-ios.sh`, then
      deploy via Xcode — all Chunk-E testing before this is simulator).
      Without cargo-about on PATH the script refuses; a ceremony build for
      the operator's own phone sets `PROXENOS_ALLOW_NO_LICENCES=1`
      (rr-licence-texts-36).
- [ ] Fleet healthy at the current epoch: `proxenos-test-client fleet
      status` shows the expected members and `installed_epoch`; capture it
      (it is also the compose input's cross-check). Healthy is each peer's
      `presence`, read on both ends of every pair the ceremony relies on,
      never a count of peers.
- [ ] The subject user uuid in hand: an audit row's `actor_user` on the
      seat(s) the grants bind (`proxenos-test-client query-audit --limit 5`
      — the query returns OLDEST rows first, which lands on the
      authoritative `user.created` row and its `username`). A grant's
      `subject_user` is the seat's local human UserId — a wrong uuid
      authorizes nobody, visibly, in audit mode.
- [ ] **Every `models` string is the provider catalog's exact id.** A
      grant is checked against the pool's `model_variant_id` byte for byte
      (`crates/proxenos-endpoint/src/serve.rs` passes the pool's id;
      `crates/proxenos-grants/src/verify.rs` compares), so an alias such as
      `claude-haiku-4-5` covers no pool whose id is dated, and on an armed
      seat that request is refused `no_matching_grant`. Before the compose,
      read the ids the bound seat's own probe produced (`proxenos-test-client
      pool list` there; register and probe the backend first if the record
      is its first) and copy them into the manifest.
- [ ] Per-seat `[grants]` posture READ and recorded — this ceremony
      installs; the arming runbook arms. *Amended 2026-09-21:* "`off`
      everywhere" was the first ceremony's precondition, not a standing
      one; name the armed seats, because §6 owes each a positive control.
- [ ] The composer tools build on the tree you are standing on.
      `spikes/iroh-mesh` is in no CI lane: at the 2026-09-21 window it did
      not compile on the open feature branch and was built from `main`
      (`results/M4-fleet-ops.md` finding 4). Record the tree and the
      binaries' hashes.
- [ ] Bitwarden vault UNLOCKED before any SSH; evidence dir staged
      (`mkdir -p ~/grant-evidence`).
- [ ] **The clock for the named metric:** the compose host is also a
      seat. t0 = the compose command's timestamp, t_end = that SAME
      host's `grant.set_installed` audit row — one clock, one machine;
      other seats' spread is recorded separately, never mixed into the
      metric.

## 2. Phone preflight

- [ ] Root fingerprint matches the fleet's standing value (Root section →
      QR + fingerprint vs `shasum -a 256 <state_dir>/mesh/root-pub.sec1 |
      cut -c1-16`).
- [ ] Signed-artifacts list present; newest row is the current epoch.
- [ ] At import (§4), the baseline line must read the current epoch and
      member count. **ABORT, no rationalization:** the loss-path or
      restore-reconciliation prompt appearing here means the phone's
      records are not what the fleet believes — resolve per the app's own
      copy before any ceremony.

## 3. Compose (Mac, the spike composer)

Write the grants manifest — the COMPLETE desired standing set:

```jsonc
// ~/grant-evidence/grants.json
{
  "refresh_interval_secs": 604800,        // optional; omit = no cadence
  "records": [
    {
      "grant_id": "offload-egress-mac",   // [a-z0-9-], composer-chosen, ≤128
      "subject_user": "<actor_user uuid from §1>",
      "seat_device_uuid": "<the seat's uuid from fleet status>",
      "class": "inference-egress",
      "binding": {
        "provider_scopes": [
          { "provider": "anthropic", "any_endpoint_host": false,
            "endpoint_host": "api.anthropic.com",
            "any_model": false, "models": ["claude-haiku-4-5-20251001"] }
        ],
        "any_request_class": false, "request_classes": ["small"]
      },
      "not_before_unix": 1786402756,      // ≈ compose-time now, never 0 — the
                                          // ceiling binds expires − not_before
      "expires_at_unix": 1788994756,      // here +30 d; ≤ the class ceiling
      "use_count": 500,                   // optional; spent per ATTEMPT
      "human_in_loop": false
    }
  ]
}
```

Content rules live in the arming runbook §2 and bind HERE, at compose:
**`endpoint_host` is the registered `endpoint_url`'s host only, lowercased,
no port, no brackets on an IPv6 literal** — the composer refuses a
non-canonical host WITH the canonical suggestion, but a wrong-yet-canonical
host renders as a perfectly correct grant on every screen and is a silent
total hosted-inference outage; only the audit-mode soak catches it. Size
`use_count` against ATTEMPTS (failover multiplies), not client requests.

```sh
cd spikes/iroh-mesh
rm -f ~/grant-evidence/request.json      # --out never overwrites
date -u +%FT%TZ | tee ~/grant-evidence/t0.txt   # ← t0, the metric's start
cargo run --bin mesh-root -- compose-request \
  --installed <the current snapshot.bin> \
  --existing <uuid> ... (every continuing member) \
  --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
  --grants ~/grant-evidence/grants.json \
  --no-installed-grants \
  --out ~/grant-evidence/request.json
```

Later ceremonies state the floor from the delivered artifact instead:
`--installed-grants <state_dir>/mesh/grant-set.bin`. With that floor the
composer also enforces the **narrow-only edit rule**: an in-place edit to
a record whose `grant_id` exists in the installed set must pass
`mint_compare` (a pure narrowing); any widening must be expressed as
omit + NEW id, so a CHANGED row on the phone is never a well-behaved
composer's widening. EXPECT in the JSON: `version: 5`, the full `grants`
block, `installed_epoch` = the fleet's. AirDrop to the phone.

**A renewal is a widening.** A later `expires_at_unix` on a carried id is
`WindowWiden`, so extending a standing record is omit + NEW id (the fleet's
convention: a `-2`, `-3` suffix), bindings byte-identical. The composer then
reports `0 carried id(s)` and `N installed id(s) not carried forward`, a
counted record starts a FRESH budget. The phone pairs each such renewal: a
revoked record and an added one whose signed bytes differ only in id,
`not_before_unix`, `expires_at_unix` and `use_count` show as ONE row under
"Reissued by this ceremony (N)", and the approve button counts them as "N
reissued" (`pairReissues` in `ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift`).
A record whose binding or any other field changed, or one that shares its
pairing key with a third record, does not pair: it shows as a revocation and
an addition. Write the expected diff in the phone's terms: the section
headers "Revoked by this ceremony (N)", "Reissued by this ceremony (N)",
"Added by this ceremony (N)" and "Changed by this ceremony (N)"
(`GrantDiff.swift`), and the line "N grants unchanged". Still hand the
approver an old → new table whose only deltas are the id and the window,
and diff the renewed bindings against the PREVIOUS set's signed bindings
at §5.

**A member drop.** `--existing` lists the members who STAY; the leaving uuid
is simply absent, and the new snapshot tombstones it (ADR 0030). Before
composing, check that the leaving seat does not serve an embedded coordinator
(`[mesh] serve_coordinator`): at gortyn/4.6 the scratch seat X did, and at
the ceremony before its drop the key-holding seat re-fed the new epoch into
X's coordinator 4 ms after its own file install, and three members took that
epoch from X before agora — left on, X would have received the dropping
epoch within milliseconds. Set `serve_coordinator = false` on the leaving
seat and restart it first
(`results/transcripts/M4.6-x-coordinator-off.txt`), so agora is the only
coordinator the drop can travel through.

## 4. Phone: approve + sign

EXPECT at import: the review opens on its own screen, each change a short
row with its full text behind its Details button (ⓘ). In screen order —
Membership (continuing members are a count, "N unchanged", listed under
"View unchanged"; with no member or relay change, the line "Members and
relays stay the same", or "Renew member certificates · members and relays
stay the same" when the request leaves the grants alone too; a refused
request shows neither; there is
no separate Relays screen: a relay change shows as its own row, the relay's
name then "Relay authorized", "Relay removed", "Relay address changed" or
"Relay region changed", and a
request whose relay list is empty adds the banner
"LAN-only — no relays authorized by this ceremony" (`ApprovalRows.swift`);
every relay change, removed member, endpoint change and capability-key
change, and every new machine whose endpoint or key a member gave up in an
earlier request, also says "If you only expected a renewal, check with the
sender first.", and "Close without signing" is then highlighted: expected
when the request was composed to make that change; a new or changed endpoint
or key that a member gave up earlier also names that member (for example
"Same endpoint as NAME, removed earlier · key unchanged"): expected only when
that machine comes back or its key moved; "Keys given up before epoch N are
not on record" is normal on a phone that signed before its key history
starts, whenever nobody is known to have held a new or changed endpoint or
key, but it clears nothing: a machine removed before epoch N shows as a
plain new one, so sign only when you expected exactly that machine)
→ **Grant plane**: `Grant set: sequence
(last) → $SEQ`, the cadence row, the fleet-scope row, then the sections —
REVOKED first and always expanded (first ceremony: none), REISSUED (§3's
paired renewals), ADDED (every
new grant's full card: seat petname + words, the subject's "any
principal, including agents" line with the NEW-user badge on first
appearance, window, budget, bindings dimension by dimension — amber `ANY`
badges, the dynamic-pointer row for any class-bounded `any_model` scope),
CHANGED with field-level old → new rows, the unchanged count. The approve
button carries the counts.

*As rendered at gortyn/4.6 (2026-09-23, two ceremonies — `future/0131`):* a
member drop shows as ONE removal row by petname, and that petname TRUNCATES
(`…3bfe6c8f5291 · bull…`) in the row naming who leaves — read the uuid suffix
it does show against the leaving uuid in the manifest; a membership change
shows no relay line, so nothing on screen says the relay set was carried; a
window that is not a whole number of days renders as raw seconds
(`(7596786 s)` where whole-day records read `(90 days)`).

**ABORT:** any REVOKED row not intended; a membership removal whose uuid
suffix is not the leaving member's; any CHANGED row whose field
deltas read wider than intended (a hostile composer's widening renders
here — that is what the rows are for); a NEW-user badge on a subject that
should already be known; a revoke-everything toggle appearing at all when
the manifest was not `records: []`.

On a rebuilt-inventory recovery, `records: []` still presents the
revoke-everything toggle with the prior count named as unknown. The rebuilt
banner does not substitute for that acknowledgment.

Face ID → sign → export **both** artifacts (`snapshot-$NEW_EPOCH.bin` +
`grant-set-$SEQ.bin` share the epoch's row) → AirDrop back. After a
keychain error at sign, close the app, open it again and look at the list
of signed artifacts: an epoch that it shows is signed, so export it. If it
is missing, import the same request again. Where nothing was recorded, it
signs. If it is refused as ALREADY-SIGNED, look at the list again, since an
import lists files too. Only if the epoch is still missing, and the app
does not say that files could not be moved or removed, or that its list
could not be read, compose a fresh ceremony id (the §3 `rm` first) — the
skipped epoch/seq numbers are the tolerated signed-but-unpublished class.

## 5. Offline artifact check (before ANY install)

```sh
cd spikes/iroh-mesh
cargo run --example verify_snapshot -- \
  ~/grant-evidence/snapshot-$NEW_EPOCH.bin <root-pub.sec1> production
cargo run --example verify_grant_set -- \
  ~/grant-evidence/grant-set-$SEQ.bin <root-pub.sec1> <any member uuid> \
  > ~/grant-evidence/verify-set-$SEQ.json
```

EXPECT: `verified: true`, `seq: $SEQ`, `scope_device_uuid: null`
(fleet-wide — the phone's only expressible shape), `record_count` = the
manifest's, `dropped_unverifiable: 0`, and EVERY record's fields equal to
what the approval screen showed — this is the read-back that catches an
artifact/approval mismatch while nothing is installed yet. Archive both
artifacts beside the epoch's others.

## 6. Per-seat install + read-back

**A wrong set reaches every online seat within seconds, and closes sessions
there; only a seat at `enforce = "audit"` keeps them open, though it has the
wrong set too.** So start on a seat that gives nothing: one with
`serve_signed_state = false` under `[mesh]` in its `config.toml` (read at
proxd's start). Do steps 1 to 5 there, then on one seat that gives. Only a set
with a higher number ends a wrong one.

**The member list first, then the grant set.** A seat hands on a set from a
file only after it has read the list file once more. With the old list still
there, a seat that the new list removes could get the set.

Then open the Grants pane, "Other machines", on that seat: every seat should
have both. One that is off takes them when it is back and another one is
online. Step 5, the positive control, stays due on every armed seat.

On the first seat (both artifacts, atomically — copy beside + `mv`; **no
restarts**: both pollers self-heal within one `snapshot_poll_secs`
interval, default 5 s):

1. `snapshot.bin` → `<state_dir>/mesh/snapshot.bin` ← the
   epoch-`$NEW_EPOCH` bytes (the standing per-epoch discipline).
2. `grant-set.bin` → `[grants].set_path` (default
   `<state_dir>/mesh/grant-set.bin`) ← the seq-`$SEQ` bytes.
   After copying, check that proxd's account can read them: a snapshot or
   grant set that is there but unreadable refuses the next start, and at a
   poll it is not installed (a grant set appends
   `grant.set_rejected{read_failed}`).
3. Read back, ALL of (`query-audit` prints OLDEST rows first — reach the
   newest with a generous `--limit` and take the tail):
   - `query-audit --kind mesh.snapshot_installed` newest row at
     `$NEW_EPOCH`;
   - `query-audit --kind grant.set_installed` newest row at `seq=$SEQ`
     with the expected record count and (on a revoking ceremony) the
     revoked ids named — **on the compose host this row's timestamp is
     t_end**;
   - the app's Grants pane (tag 99 — the read surface): the installed
     set renders at `$SEQ` with every record's semantics.

   `query-audit` prints ONE JSON array, not JSON lines; bookmark each
   kind's last `sequence` BEFORE the ceremony and read back with `--since`.
4. A refused candidate surfaces as `grant.set_rejected` with the reason
   (`rollback_refused` on a stale seq; a verify failure names itself; a
   file proxd could not read is `read_failed`, or on Windows
   `custody_refused` when it or `mesh` is owned by, or grants, another
   account) — an absent
   row plus an absent install row means the file never landed at
   `set_path`; fix the path, the poller takes it on the next tick.
5. **On every ARMED seat, the positive control** (the arming runbook §4's,
   re-run because the set changed under it): one served SIGN with each
   renewed signing record's key through a brokered sandbox —
   `grant.allowed{grant_id: <the NEW id>, advisory: false}` adjacent to
   `agent.request{outcome: served, key_covered: true}`. A failure is tier 3
   (§8): compose `$SEQ + 1` now.

fsn1 (agora): publish the epoch, then make it durable. No grant set on fsn1, by design.

1. From the compose host:

       coord-publish publish --snapshot snapshot-$NEW_EPOCH.bin \
         --previous <the snapshot fsn1's boot file holds now> --target hosted \
         --secret <a member's transport secret> --root-pub root-pub.sec1 \
         --agora-id <fsn1's coordinator id> --relay-url <fsn1's relay URL> \
         --voucher <the cached relay voucher> --policy production

   - `--previous` is the file in fsn1's `/etc/proxenos-agora/snapshot.bin` before this ceremony
     (the last epoch you made durable there), not the newest epoch the fleet holds. Members
     re-feed fsn1 on their own, so what it serves can be newer than its boot file.
   - Exit 0 and no `REVOCATION` line: nothing was taken away; still do step 2 (fsn1 restarts
     onto its boot file, so it must hold every epoch), then step 3.
   - Exit 4 with `REVOCATION dropped=… newly_revoked=…`: the publish installed, but agora
     holds it in memory only. Until step 2, an fsn1 restart admits the revoked device again
     (`owed/release-readiness/t13/48`).
   - Exit 2: a stated-intent refusal (a missing `--target`, or a `--previous` that is not
     older than this epoch); fix the arguments, nothing was published.
   - Exit 3 (`publish refused`) or 1 (transport): nothing installed; read the reason.
2. Make it durable: `scp snapshot-$NEW_EPOCH.bin` to fsn1, then `install -o proxenos -g
   proxenos -m 0600 … /etc/proxenos-agora/snapshot.bin`. **Do not reload or restart
   proxenos-agora for it**: the publish already installed the epoch, a restart reads the
   file, and on fsn1 a SIGHUP also clears every tenant's epoch floors (hosted mode).
3. Re-run step 1's command with `--durable-confirmed` added: exit 0 records that the
   boot file now holds this epoch. A retry is safe: the publish is already current.

Until the attended fsn1 check (future/0327) has run once, step 1's `--voucher` path is proven
against a local gated relay only; if step 1 cannot reach fsn1, do step 2 and record the
failure.

## 7. Durability + the phone backup

- [ ] Every proxd seat has both (§6, "Other machines"), or got the files by
      hand; the archive holds both artifacts + the verify JSON; fsn1's boot
      file holds `$NEW_EPOCH` and step 1's re-run with
      `--durable-confirmed` exited 0.
- [ ] **Phone backup NOW** — after the ceremony, never between sign and
      fleet convergence: *restore only from a backup taken at your
      current epoch AND grant seq; anything older is an identity event
      the engine will refuse loudly* (both floors now demand the
      operator's typed reconciliation values — epoch from the Fleet
      pane, grant seq from the Grants pane — when the restore witness is
      missing). A backup does not save the root itself: in the drill of
      2026-09-30 (`results/restore-drill-0069.md`) a restored root could
      not sign.

## 8. Rollback is a NEW set

Everything here is the arming runbook §5, restated once: posture tiers 1
and 2 (audit / off) change enforcement, never authorization, in seconds;
**tier 3 — the only way to change a verdict — is THIS runbook again at
`$SEQ + 1`** ("sign and deliver a corrected set at `seq + 1` (the signer
owns the sequence) and deliver; install-iff-greater takes it and the diff
is recorded in the `grant.set_installed` row, including the ids the new
set revoked by omission"); tier 4 is the single-grant ledger re-arm.
Rolling the set back to an earlier seq is refused
(`grant.set_rejected{rollback_refused}`), and deleting `grant-set.bin`
disarms nothing — the arming runbook §6's trap. The phone never rolls
back: `$SEQ` stands, and a corrected world is always the next seq.
A corrected set travels as the wrong one did: put it on one seat.
