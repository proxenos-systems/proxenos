# future/0069 — on-device restore drill: witness death and SE-key survival

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Not blocking. Operator-run hardware drill backing the
> gortyn/1.1 session-H restore witness (`ceremony-restore-witness`,
> `RestoreReconciliation` suite); the guard is designed to be safe under
> EITHER outcome of the one unresolved platform question, so the drill
> sharpens the threat model rather than gating a release.
> **Resolved:** the restore drill (2026-09-30) — witness death observed on
> hardware after encrypted AND unencrypted same-device restores; Finder's
> "Restore Backup" erased first on iPadOS 27, and the restored SE root
> failed at Sign. Record: `docs/prds/gortyn/results/restore-drill-0069.md`.

The session-H restore-reconciliation gate rests on platform behavior
verified against Apple documentation and DTS statements (recorded with
citations in `docs/architecture/mesh-cert-crypto-review.md` → "Platform
custody"), but two claims have no authoritative same-device answer and
deserve one empirical run on real hardware:

1. **Witness death.** `kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly`
   items are documented as never backed up, so a same-device
   erase-and-restore must leave the witness ABSENT while the
   baseline/anchor items return. Documented clearly; still worth one
   observed run, because the entire detector is this asymmetry.
2. **SE-key survival under the Finder no-erase flow.** Erase All Content
   and Settings is a Secure Enclave anti-replay boundary (old SE key
   blobs become permanently unusable), so iCloud restores — which require
   an erase first — cannot leave a restored phone able to sign. Finder's
   "Restore Backup" does NOT factory-erase, DTS has never addressed that
   flow, and the one empirical report (iOS-11-era) is ambiguous. If the
   SE root still signs there, the restored-phone attack the witness
   exists to catch is real end to end; if it does not, the witness is
   defense-in-depth over a dead scenario (and over the SoftwareSigner /
   future signer platforms of ADR 0011, which have no SE at all).

Drill (operator, dev phone, ~30 minutes): record the current baseline
epoch and witness presence → Finder-encrypted backup → sign one throwaway
epoch (advances records past the backup) → Finder "Restore Backup" (no
erase) → observe: (a) the reconciliation banner appears (witness gone,
records present and rolled back); (b) whether a reconciled ceremony can
complete a signature (SE key usable) or fails at the SE layer; (c) after
a completed ceremony, the witness is re-armed. Repeat once via
erase-and-restore for the (2) contrast. Evidence lands beside
`docs/prds/gortyn/results/`.

Either (b) outcome is handled by shipped code — usable → the gate + human
floor carry the case; unusable → signing fails loudly at the SE layer —
so this entry closes with the evidence recorded and the threat-model
"Found later" M2 residual updated to name the observed behavior.

## Resolution (2026-09-30)

Run on a spare iPad (iPadOS 27.0.1, macOS 27.0 / Finder 27.0) holding the
test mesh's throwaway root, against real seats; the record and its
transcripts are `docs/prds/gortyn/results/restore-drill-0069.md`.

1. **Witness death: matched.** After a same-device restore the baseline and
   anchor came back and the witness did not; the reconciliation banner
   appeared on import. Observed for an encrypted AND an unencrypted Finder
   backup. The replay ledger rolled back with the records (an
   already-signed request re-imported without refusal).
2. **SE-key survival under the no-erase flow: not available to test.**
   Finder's "Restore Backup" erased the device before restoring, for both
   backup kinds, so the premise above (Finder does not factory-erase) did
   not hold on this OS. After each restore the root's blob loaded and the
   first Sign failed at the SE (`CryptoTokenKit -10`, "unable to sign
   digest", no Touch ID prompt) — consistent with erase as the SE
   anti-replay boundary.
3. **Witness re-arm after a reconciled ceremony: not observable** — no
   ceremony could complete on a restored root. The re-arm path is the same
   `store.save` that armed the witness on every completed ceremony of the
   drill (an import after root-2's genesis showed no banner).

The threat-model M2 residual and `mesh-cert-crypto-review.md` → "Platform
custody" now name the observed behaviour. The recovery cost the drill
surfaced is `future/0173`.
