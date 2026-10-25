# Seq-13 signing — the combined set for ruling (DRAFT 2026-10-22, tab gortyn-8.5; composed by compose-31.sh)

Epoch 30→31, grant seq 12→13. Keepers: all 5 members (mac-dev 47a22b92, odin-dev c41d6486, mjolnir 605462cd,
agora 23ce9d5d, pub e1f22cd0). 0 new. The relay ceiling is unchanged (fsn1).

## Records

| id | seat | shape | min build to INSTALL | min build to USE |
|---|---|---|---|---|
| A `touch-odin-dev-github-finite-1` (7.5) | odin-dev | allowance new, HITL, key `0W4tWC…1Tuo`, GitHub, `git`, userauth, 6 uses, expires 2026-12-20T18:14:25Z (ruled 2026-10-22) | running `a0fa773` ✓ | a phase-7 build (YubiKey factor) for L1; `a0fa773` is pre-phase-7 |
| B `touch-mac-dev-github-finite-2` (7.5) | mac-dev | allowance new, HITL, a NEW key (ruled (b)): `SHA256:GtSwEbzz…BIT8`, proxenos-touch-finite-mac-dev-2026-10, ED25519, GitHub, `git`, userauth, 6 uses, expires 2026-12-20T18:14:25Z (ruled 2026-10-22) | running `106b22a` ✓ | Touch ID on phase-6 ✓; L2's YubiKey row needs phase-7 (7.5's call) |
| (c) `ssh-signing-mac-dev-odin-dev-from-mjolnir-1` (8.5) | mac-dev | STANDING ssh-signing, key `17bkgg…3vVw`, requester mjolnir only, `allow_self_requester: false`, odin-dev's 3 host keys, `dustin`, userauth, no budget, 7 d from the compose clock (ruled 2026-10-22) | ✓ | mac-dev `serve_agent = true` (≥ gortyn/4.2 ✓) + a restart; mjolnir on the phase-8 head (the 8.3 host pipe door) |
| (d) `ssh-odin-dev-from-mjolnir-1` (8.5) | odin-dev | ssh-admission, dialer mjolnir, `ssh`, 7 d from the compose clock (ruled 2026-10-22) | ✓ | odin-dev already serves ssh ✓ |
| the seq-12 records carried byte-identical | — | unchanged | ✓ | — |
| dropped by omission: `touch-mac-dev-github-finite-1` (spent; ruled 2026-10-22) | mac-dev | REVOKED row | — | — |

**Record A, the phone-copy disclosure** (gortyn-7.5, accepted by proxenos-cf, verbatim): "The phone's card for this
record will say '(today: Touch ID at this seat)'. That copy predates phase-7; at odin the approval is the YubiKey
39070350 (PIN + touch). Every other clause on the card holds. The phone's copy is corrected by its next build from
main after phase-7 merges (P7-4)." Source: the seq-12 phone screenshot
`~/grant-evidence/8-ops/ceremony/phone/Screenshot 2026-10-15 at 14.41.41.png` (main's copy); phase-7's
`GrantDiff.swift` drops the factor name (`e8a1924e`, `bba18c79`, `ab2e3caf`).

(c) and (d): the operator ruled C1 + (i) + 7d (2026-10-22): mac-dev `serve_agent` is on for L3 only, then off. Their window is `CD_WINDOW` in compose-31.sh: `7d` counts from the compose clock N, not from L3, so L3 must run within 7 days of the compose; `long` is the standing set's 2026-12-20. If the ruling is C2 or C3, the script is re-cut.

## Build compatibility: no update has to land before the install

- The grant record format is unchanged since compose-30's tools head `b63e7072` on main, gortyn/phase-7 and
  gortyn/phase-8: `crates/proxenos-grants/src` and `spikes/iroh-mesh/src/grants.rs`. Phase-7 changes only
  `approval.rs` (`FACTOR_KINDS`), which is local approval, not the wire. `proto/` has no grant change.
- Every shape above already rides in seq 12, which every member installed on 2026-10-15 (`install-30-*.txt`).
- The epoch-31 snapshot is v3. Main's T8.3 member-cert ceiling (`6c9514d3`, 90 d + 1 d) is stricter but only drops
  a cert over the ceiling. The phone mints 30 d (`CeremonyEngine.swift:17`), so old and T8.3 verifiers both accept it.
- fsn1 (on main `d8bdf09d` since 2026-10-22 18:53:43Z): agora takes only the snapshot, as on 0.27.2, and `pub` is not installed separately (`M6-fleet-ops.md:162`).
- So the fsn1 proxd update, the seat bundle installs and the ceremony install can go in any order.

## A deliberate effect: every member cert is re-minted

The phone signs at `last_signed + 1` and re-mints ALL certs (`CeremonyEngine.swift:6-10`), each with a fresh 30-day
window (`:17`, `:457-462`). The certs move from the 2026-11-14 lapse to the ceremony day + 30 d; the exact dates
come from the ceremony's `notAfter`, not from this estimate. That pays the certs-only re-mint owed by 2026-11-07,
but the item is not retired: the next certs-only re-mint is owed about 7 days before the new lapse (about 2026-11-14
for a 2026-11-21 lapse). The standing grants and K_U stay at 2026-12-20, unaffected.
