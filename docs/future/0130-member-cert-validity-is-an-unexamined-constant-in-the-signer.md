# future/0130 — member-cert validity is an unexamined constant in the signer

> **Status:** Open
> **Kind:** design-input
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2). It was **Gate BETA** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06), which it met with the line of 2026-12-12 at the end. Every ceremony
> re-mints every member cert with `not_after` = signing time +
> `CeremonyEngine.defaultValiditySeconds`
> (`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift`), which was 30 days
> until 2026-10-11 and is 90 days from that change (release-readiness R4; see
> its 2026-10-11 note). The
> value has two references in the app, no UI, no composer flag and no recorded
> rationale, and until release-readiness T8.3 (2026-10-21; its note below) no
> verifier enforced a ceiling on it — envelopes cap at 7 days and grants at
> their class ceiling, a member cert at nothing. With renewal a
> manual, attended, AirDrop-proximity ceremony, 30 days makes the cert the
> fleet's binding cadence and its lapse a synchronized cliff: all nine certs are
> minted in one Face-ID window, so a missed ceremony plus any daemon restart
> partitions the whole fleet — including the mesh path to the loopback-only
> seats — and at `on` it is a silent git outage in sandboxes. Surfaced at the
> gortyn/4 fleet-ops window (2026-09-21,
> `docs/prds/gortyn/results/M4-fleet-ops.md` finding 1), whose early run moved
> the cert deadline by seven days while every grant it minted runs ninety.
> (Since `future/0120`'s fix the lapse alone partitions the fleet: this item's
> 2026-11-29 correction.)
> **Trigger:** the live-factor-channel ADR (use-driven refresh), which decides
> the number; or, before it, use-driven refresh slipping past mid-October
> 2026, or an expected absence from the phone + composer of more than about
> two weeks — either flips the constant to 90 days as a stopgap.
> **Related:** [future/0100](0100-ceremony-grant-auto-extension.md) (the
> grant-side twin), [future/0116](0116-aging-band-warning-names-only-the-set-age.md),
> [future/0120](0120-membership-is-time-blind-between-snapshot-installs.md),
> [future/0131](0131-the-approval-surface-after-the-first-renewal-shaped-ceremony.md).

## 2026-10-11: the stopgap taken — 90 days (release-readiness R4)

The trigger above fired: the re-root (release-readiness W3) and the
cutover's attended windows make the phone + composer absence long, so the
constant moved to 90 days in its own commit on `release-readiness/beta`,
per the table below. It reaches `main` with the beta branch, as check 3's
one enumerated expected FAIL (`ios/tools/assert-bounded-egress.sh`), which
the script's one `APPROVED_CHANGES` entry now passes
(owed/release-readiness/t9/23). A phone signs 90-day certs only from a build
carrying the change, so the old-app fallback still mints 30. Nothing else
moved: no verifier ceiling, no composer flag, no approval-screen date (`future/0131`; T3 pass 1 adds
the `not_after` line). This item stays **Open** until a 90-day ceremony is
observed — the W2 test-mesh rehearsal — and the "What the ADR inherits"
list below stays the ADR's.

## Ruled 2026-09-21: it stays 30 days for now

Decided with the operator at the window. The reasoning, so it can be re-opened
if a deciding fact changes:

- **The number is decided once, with the refresh interval known.** Validity
  should be about two to three times the interval between refresh
  opportunities. Today that opportunity is an attended ceremony; with
  approval-driven refresh it is "whenever the phone approves anything", and
  the right validity is then short — an unused fleet decays, a used one
  persists. Changing the signer's constant to a stopgap now and again within
  weeks is churn in the most sensitive file in the tree.
- **The cadence does not bind meanwhile.** Ceremonies since July have been
  3–15 days apart, driven by development; gortyn/4.6 needs an omission
  ceremony and a detach ceremony (P4-56), and the live-factor phase is
  phone-heavy. Each re-mints every cert for another 30 days.
- **Changing it is cheap when wanted.** `assert-bounded-egress.sh`'s
  byte-unchanged list is a merge-base tripwire proving a change that CLAIMS
  not to touch the signing paths did not — not a freeze; a deliberate
  one-line edit is legitimate, its diff goes in the commit body (and, since
  owed/release-readiness/t9/23 runs the check in CI, its exact transition
  goes in the script's `APPROVED_CHANGES`), and nothing
  on the wire or in the committed vectors moves. The cost is that there is no
  iOS CI lane: build, deploy to the device, and confirm the baseline line
  still reads the current epoch and member count. (Since 2026-10-08 CI's
  `ios` lane builds the app and runs its unit tests on a simulator; the
  device deploy and the baseline check stay manual.)

## What the stopgap number would be, and why

| validity | aging WARN (fires when a cert expires within half the 90-day staleness ceiling) | validity-only ceremonies a year | against the bounds the system already declares |
|---|---|---|---|
| 30 d | ALWAYS on — `future/0116`; the instrument is useless | 12 or more | tighter than the 90-day set-staleness bound it sits beside |
| 60 d | from day 15 | about 6 | — |
| **90 d** | **from day 45 — the half-life** | about 4 | equals the set-staleness ceiling AND the smallest grant class ceiling: one fleet-wide horizon |
| 180 d | too late to matter | unchanged — 90-day grants force the cadence | exceeds the staleness bound; buys nothing |

What a longer cert costs in security is small: revocation is by epoch and
swept every tick, and expiry is judged once, at snapshot install
(`future/0120`), so it bounds only a revoked seat that never hears the newer
snapshot — a case the 90-day staleness ceiling already accepts.

*Corrected 2026-11-29: since `future/0120`'s fix, expiry is judged at each seat's clock, not once at snapshot install: a member is out at its certificate's expiry on every seat, and a fleet whose certificates lapse together reaches no seat over the mesh from that instant (owed release-readiness/t13/110). The cost argument above predates that.*

## What the ADR inherits

- **A seat-side ceiling on member-cert validity**, enforced at `verify_cert`
  like the envelope's and the grant classes'. Verifier policy is
  strictness-only, so adding one is allowed; it must exist before validity
  becomes a variable the signer chooses per ceremony.
- **Refresh only below half-life.** A refresh is a new epoch — a snapshot
  publish and a sweep wake on every seat — so one per approval is churn; one
  per half-life is the sliding window.
- **The refresh is a line on the approval**, never silent: "also renews N
  seats to DATE". Today's approval says "a re-mint refreshing validity
  windows" and shows no date at all (`future/0131`).
- **Most of the mechanism exists**: a validity-only re-mint is
  `compose-request --grants-none`, and the coordinator already distributes
  snapshots install-iff-greater. What is missing is the request reaching the
  phone without AirDrop.
- **The cliff stays synchronized** — every ceremony re-mints all certs — so
  the warning has to work (`future/0116`) and the days-to-lapse belongs in
  front of the operator, not in a DEBUG row.

## The release half is resolved (2026-10-21, release-readiness T8.3)

**Resolved (release half):** release-readiness T8.3 (B2, 2026-10-21). This
closes the first inherited item above, the seat-side ceiling.
- `verify_cert` refuses a member cert whose `not_after` is more than 90 days
  plus a one-day clock-skew allowance past the verifier's clock: a
  remaining-life bound, and the last check.
- A seat that dropped a cert for the ceiling re-verifies the same installed
  bytes once its clock admits it, so the seat heals when its clock corrects.
- Deviation from D8 option A: none.
- The Root half waits for R4 to reach `main`: an optional shorter lifetime
  chosen at the ceremony, with 90 days as the default and the maximum.
- Pinning tests: `ceiling_boundary_table` and its proptest twin
  `ceiling_admits_exactly_the_ruled_range`
  (`crates/proxenos-mesh-cert/tests/format_freeze_*.rs`), and
  `a_ceiling_drop_heals_on_the_same_bytes_without_a_new_epoch`
  (`crates/proxenos-mesh/src/supervisor.rs`). Each was proved to
  discriminate by a non-author splice run (`T8.3.jsonl`).

The item stays **Open** for the rest of its list. Refresh below half-life,
the refresh line on the approval and the number itself remain with the
live-factor-channel ADR. The 90-day stopgap is R4 (`55c113b2`, on
`release-readiness/beta`).

## Ships open for Gate BETA (2026-12-12)

The line under which the beta ships with this item open, as the operator accepted it
(rr-0130-shipopen-2, correcting rr-0130-shipopen-1 after `future/0120`'s fix):

future/0130 ships open for Gate BETA (operator, 2026-11-15; corrected 2026-12-12). Shipped: 90-day
member certs (R4), a seat-side ceiling that refuses any longer cert (T8.3), and the cert expiry date
on every approval (T3). Open until the live-factor-channel ADR: a shorter lifetime chosen at the
ceremony, refresh below half-life, an approval line naming the seats a ceremony renews, and the
number itself. The beta's residual: renewal stays a manual, attended ceremony on the phone, and
every cert in a mesh lapses at the same moment. At that moment every seat refuses the lapsed members
and closes their connections within a tick (`future/0120`, #891), so the mesh's seats stop reaching
each other over it, agent forwarding included (under enforcement `on`, a silent git outage in
sandboxes), and no seat warns before the lapse (`owed/release-readiness/t13/110`). The tester notice
states the 90 days and the lapse.
