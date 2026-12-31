# owed/release-readiness/t13/48 — a restarted relay is refilled by a revoked member's retained snapshot

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** after 1.0: After a relay restart a revoked device holding an older signed snapshot
> can be admitted again until a member of both epochs reconnects (derived at up to about 105 s,
> unbounded with none online); the release ships with this by the accepted-risk line already
> written for REL-9 (`README.md` Appendix B, the Gate RELEASE entry for 0056; lines 5723-5730 at
> 6926b8cf; the item's grant-plane-8) (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness grant-plane, Part B(i) (future/0056 item 5, hypothesis H5b), measured hermetically; filed owed with an accepted-risk line in the REL-9 exit by the operator's ruling grant-plane-8 (c)+(a); number assigned by proxenos-cf

## The gap

Agora's membership state is RAM-only, by the ZDR rule. A relay restart therefore forgets every
slot, every installed snapshot and every epoch floor (hardening H3's replay bar is
process-lifetime: `slots.rs` `clear_epoch_floors`, audit P32).

**Hosted relay (H5b).** After a restart, the tenant's slot is empty and warming. A device R that
was revoked at epoch E2 still holds its own validly signed E1, which names R. R can:

- obtain a relay voucher, which names the ROOT and is issued on the POSTed root public key with
  no endpoint binding;
- fetch first, and get `SendMeYours`;
- publish E1. The empty slot installs it: the H3 self-inclusion clause passes (R is in E1) and
  the floor is 0.

From then on:

- R is admitted again.
- A member N added at E2 is stranded: the slot is filled and N is not in E1.
- A seat claiming an older epoch is served E1, a set naming R.
- The warming cap (`WARMING_MAX_CONCURRENT = 2`) is fillable by R plus one minted key, which
  denies a real member's bootstrap meanwhile.
- R chooses which retained epoch to replay. It picks the one whose overlap with the online
  current members is smallest.

The window closes only when a member of BOTH E1 and E2 fetches. Its claim is ahead, so it is
asked to send its own, and it re-feeds E2. R is then torn down as revoked (code 2), and E1
cannot reinstall without another restart. With no online member of E1 ∩ E2 the window does not
close.

**Self-hosted agora (H5a).** A single-mesh agora restarts on its boot file, which the service
never writes. After a revocation whose boot-file refresh was skipped, the restart alone admits R
again, with no attacker action. It lasts until an E2 holder re-feeds. Part B(ii) makes the
missing boot-file step loud at publish time (`coord-publish`'s revocation exit). It does not
close the window.

*2026-12-31: a single-mesh agora also ends with an error when its coordinator's endpoint closes
by itself, and a service manager may then start it again: one more cause of such a restart.*

Already recorded as a residual elsewhere:

- `store.rs` `install_gated`: "after a relay restart the floors reset and an old validly-signed
  snapshot installs".
- `slots.rs` (P32).
- `future/0058`, which treats a restart as the RECOVERY. Here the restart is the TRIGGER.

## Bounds

- **Measured** (Mac, loopback, one run each, 2026-11-04). The closing fetch and publish take
  3.42 ms hosted and 3.38 ms self-hosted. Pins:
  - `crates/proxenos-agora/tests/coord/main.rs`
    `hosted_multitenant::a_restarted_hosted_slot_readmits_a_revoked_member_until_a_both_epoch_member_refeeds`
  - `a_self_hosted_agora_restarted_on_a_stale_boot_file_readmits_until_a_member_refeeds`
- **Derived, not measured.** In the field, the window is how long the both-epoch member takes to
  reconnect after the restart. That comes from its coordinator client's backoff:
  - `supervisor.rs` `backoff_delay`: 1 s doubling to a 60 s cap, plus up to 25% jitter.
  - `DIAL_BOUND`: a hanging dial is bounded at 30 s.
  - About 1-3 s after a short downtime.
  - Up to about 105 s once the downtime exceeds a minute or two.
  - Unbounded with no online member of E1 ∩ E2.
  - *2026-12-31: up to about 75 s more if the relay has refused that member's list for minutes, for
    example because it was busy: the member then sends the same list again only after a wait that
    grows to about a minute (t9/189).*
- **Preconditions:** a relay restart (or a self-hosted restart on a stale boot file), R's
  retained snapshot, and R's endpoint key. On the hosted relay, R also needs the root's public
  key to obtain a voucher. Seats that already installed E2 keep refusing R, because install is
  iff-greater and the membership gate is symmetric.

## Candidate fixes (ADR-level; each redraws or touches the RAM-only ZDR line)

1. **Persist per-root epoch FLOORS only.** A number per root hash, no membership and no snapshot
   bytes. A restarted slot then refuses any fill below the last epoch it installed. This is
   per-tenant durable state on the hosted relay: an ADR 0012 / ADR 0028 question, and the CI
   `cargo tree` deny-step's scope.
2. **A restart holding period.** A restarted slot defers its first fill for a bounded interval,
   long enough for online members to redial and re-feed, then installs the highest epoch
   offered. No durable state, but it delays every tenant's recovery and does not help with no
   member online.
3. **Neither, as an accepted risk.** This is the release posture, by the operator's ruling
   grant-plane-8 (the REL-9 exit's accepted-risk line).
