# future/0242 — Attestation-chain verification against Yubico's pinned root

> **Status:** Open
> **Kind:** hardening
> **Severity:** minor
> **Blocking:** Not a release gate. The prerequisite of the gortyn/phase-7
> PRD's §Deferred fleet-scope PIN + touch: a peer relying on ANOTHER seat's
> attestation makes the chain load-bearing, where today only the seat's own
> enrollment reads it. Until the chain is verified, a Mac enrollment's policy
> claim is attestation-read, not token-read (decision 18's trust note): a
> forged attestation DER passed to `enroll --attestation` could claim
> `pin_touch` for a slot whose touch policy is CACHED, and the one proving
> signature cannot tell the two apart (a first use touches either way).
> Decision 18's read-time refusal predicate does NOT close this hole: a
> forged DER carries a forged ALWAYS / ALWAYS, and the predicate trusts the
> decode; only chain verification does.
> Forging it needs the daemon's uid, which ADR 0034 says needs no touch at
> all — no new authority — but a row's `factor_policy` could then misstate
> the seat's own posture. Nothing closes it today: gortyn/7.2a's `enroll`
> cross-check against GET METADATA / GET SERIAL (P7-8) closes it on Linux
> for files `enroll` wrote, and every sign reads the token's policy and
> origin (amended 2026-10-15, the gortyn/phase-7 code security review's
> S2); on the Mac gortyn/7.2b keeps that cross-check on a G4 pass (its
> default, a stated deviation if dropped).
> **Trigger:** (1) the phase that adds fleet-scope PIN + touch (`phone_signed`
> registration; re-presenting peer-bound records) — then the chain is
> load-bearing and this item is its prerequisite; (2) G4 failing, or 7.2b
> dropping the Mac cross-check; (3) the gortyn/phase-7 close — re-assess,
> not a gate.
> **Related:** `docs/prds/gortyn/phase-7-yubikey-approval.md` (decision 18
> and its trust note; decision 4; §Deferred; §Review record round 3, PC3-1),
> `docs/decisions/0034-runtime-human-approval.md` (decision 6: PIN + touch
> at fleet scope is a later decision), `future/0097`.

## Where the fix lands

Decision 18 makes the attestation decode ONE Rust function in the small
`proxenos-piv-attestation` crate, called by the daemon's `read_enrolled` on
EVERY read, by the Linux helper at `enroll`, and by the Mac helper through
the `proxenos-factor-ffi` staticlib. The format-2 enrollment file already
stores the attestation leaf (`attestation_der_hex`) and the issuer
(`attestation_issuer_der_hex`, slot f9's device certificate, stored as given
and never decoded today — it has no slot CN and no `.3.8` policy, so it
cannot pass the leaf decode). Chain verification — the leaf signed by the
stored issuer, the issuer chaining to Yubico's PIV attestation root, the
root PINNED in the crate — lands in that one function, so every caller and
every daemon read get it at once, with no format-2 field change: the
inputs are already on disk.

## What stays true without it

- Nothing is ever approved without a PIN and a touch at the seat; the
  chain decides only whether the POLICY CLAIM on the row is token-backed.
- `seat_enrolled` adds no authority (phase-7 decision 8): the uid that could
  forge an attestation already holds the agent socket.
- Once 7.2a lands, the Linux cross-check reads the policy from the token
  itself; the Mac does the same on a G4 pass (7.2b). Since the code
  security review's S2, every sign on both platforms re-reads the token's
  origin and policy pair too, so a slot off PIN ALWAYS + touch ALWAYS, or
  imported, never reaches `ready` (`key_invalidated`).
