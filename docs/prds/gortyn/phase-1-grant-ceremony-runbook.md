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
  structurally untouched, `last_signed_seq` does not move).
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
- **Delivery is per-seat files; nothing distributes the set for you.** The
  coordinator carries membership snapshots, NOT grant sets (carriage is a
  recorded future); the set reaches each proxd seat as a file at
  `[grants].set_path`. agora and pub take no grant set (not proxd seats);
  fsn1 gets only the ordinary epoch boot-file refresh.
- **Install is inert by default.** Every seat ships `enforce = "off"`;
  installing a set changes no request handling anywhere until a seat is
  taken through the arming runbook. That is what makes this ceremony safe
  to run before any enforcement decision.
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
- [ ] Fleet healthy at the current epoch: `proxenos-test-client fleet
      status` shows the expected members and `installed_epoch`; capture it
      (it is also the compose input's cross-check).
- [ ] The subject user uuid in hand: an audit row's `actor_user` on the
      seat(s) the grants bind (`proxenos-test-client query-audit --limit 5`
      — the query returns OLDEST rows first, which lands on the
      authoritative `user.created` row and its `username`). A grant's
      `subject_user` is the seat's local human UserId — a wrong uuid
      authorizes nobody, visibly, in audit mode.
- [ ] Per-seat `[grants]` posture confirmed `off` (or absent) everywhere —
      this ceremony installs; the arming runbook arms.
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
            "any_model": false, "models": ["claude-haiku-4-5"] }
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

## 4. Phone: approve + sign

EXPECT at import, in screen order — Membership (every continuing member
unchanged) → Relays (unchanged) → **Grant plane**: `Grant set: seq
(last) → $SEQ`, the cadence row, the fleet-scope row, then the sections —
REVOKED first and always expanded (first ceremony: none), ADDED (every
new grant's full card: seat petname + words, the subject's "any
principal, including agents" line with the NEW-user badge on first
appearance, window, budget, bindings dimension by dimension — amber `ANY`
badges, the dynamic-pointer row for any class-bounded `any_model` scope),
CHANGED with field-level old → new rows, the unchanged count. The approve
button carries the counts.

**ABORT:** any REVOKED row not intended; any CHANGED row whose field
deltas read wider than intended (a hostile composer's widening renders
here — that is what the rows are for); a NEW-user badge on a subject that
should already be known; a revoke-everything toggle appearing at all when
the manifest was not `records: []`.

On a rebuilt-inventory recovery, `records: []` still presents the
revoke-everything toggle with the prior count named as unknown. The rebuilt
banner does not substitute for that acknowledgment.

Face ID → sign → export **both** artifacts (`snapshot-$NEW_EPOCH.bin` +
`grant-set-$SEQ.bin` share the epoch's row) → AirDrop back. A signing
retry after a keychain error refuses as ALREADY-SIGNED: compose a fresh
ceremony id (the §3 `rm` first) — the skipped epoch/seq numbers are the
tolerated signed-but-unpublished class.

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

Per proxd seat (both artifacts, atomically — copy beside + `mv`; **no
restarts**: both pollers self-heal within one `snapshot_poll_secs`
interval, default 5 s):

1. `snapshot.bin` → `<state_dir>/mesh/snapshot.bin` ← the
   epoch-`$NEW_EPOCH` bytes (the standing per-epoch discipline).
2. `grant-set.bin` → `[grants].set_path` (default
   `<state_dir>/mesh/grant-set.bin`) ← the seq-`$SEQ` bytes.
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
4. A refused candidate surfaces as `grant.set_rejected` with the reason
   (`rollback_refused` on a stale seq; a verify failure names itself) —
   an absent row plus an absent install row means the file never landed
   at `set_path`; fix the path, the poller takes it on the next tick.

fsn1 (agora): ordinary epoch boot-file refresh only —
`scp snapshot-$NEW_EPOCH.bin` + `install -o proxenos -g proxenos -m 0600
… /etc/proxenos-agora/snapshot.bin && systemctl reload proxenos-agora`
(reload, not restart: boot-file-only). No grant set on fsn1, by design.

## 7. Durability + the phone backup

- [ ] Every proxd seat's two files landed (§6); the archive holds both
      artifacts + the verify JSON; fsn1's boot file refreshed.
- [ ] **Phone backup NOW** — after the ceremony, never between sign and
      fleet convergence: *restore only from a backup taken at your
      current epoch AND grant seq; anything older is an identity event
      the engine will refuse loudly* (both floors now demand the
      operator's typed reconciliation values — epoch from the Fleet
      pane, grant seq from the Grants pane — when the restore witness is
      missing).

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
