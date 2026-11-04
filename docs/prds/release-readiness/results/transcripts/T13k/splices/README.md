# T13k splices — B20's verifier batches (head 8de54fb8)

The seven patches below are the ones the non-author verifiers applied, byte for byte, in the runs
T13k's close texts cite. Each was applied with `git apply` to a clean tree at 8de54fb8, run once
under panoptest `discriminate`, and reversed. The superseded author runs of S5–S7 are named, not
cited: by full id in P3-17's 2026-11-04 dated note, abbreviated in the close-text block.

| Patch | sha256 | Verifier run (MET) | Host |
|---|---|---|---|
| `S1-f10-attenuate-whole-policy.patch` | `23798dc96f902830da0b44e510babaa1a04e69105e8a8b0c43c1d75ebc945814` | `20261104-060646Z-9740-000000` | mac-dev |
| `S2-f6-no-resolve-deadline.patch` | `d703bf8f51c18d14c03b28dbc783a503e1fb5cd27ddba9f94206024729a2f9da` | `20261104-060718Z-11137-000000` | mac-dev |
| `S3-f6-lookup-drops-its-permit.patch` | `f9df6b2085e2f308e5ea4723cd8ad6f1c4f5b48d6e33fb385ef9cb5a06cc4a87` | `20261104-060754Z-13225-000000` | mac-dev |
| `S4-f7-shared-iterator-drops-the-http-gate.patch` | `1060f691db374eae5e8b51d22af7a2fd00bad97888cb43e3cea3b89db0c451a3` | `20261104-060823Z-16962-000000` | mac-dev |
| `S5-f2-g1-admitted-protocol-pinned-to-https.patch` | `d19cca73450d340e76efca137fad11f45d396d5b4f2dc94a29ff9ac3976baafb` | `20261104-062528Z-857517-000000` | odin |
| `S6-f2-g1-identityagent-line-dropped.patch` | `5a6ac4676bf045e836179b1240a2c3721f75e0c4a51e527faaeeff7c64e27255` | `20261104-062543Z-863271-000000` | odin |
| `S7-f2-g1-presence-checked-once-per-connection.patch` | `51c92ad6ad3a103b703483caf84fc740bc96870a04a870bd418b78c6fc500a61` | `20261104-062557Z-868761-000000` | odin |

Controls (no patch, VIOLATED): mac-dev `20261104-060858Z-22282-000000` (S1–S4's three pins, 3
passed); odin `20261104-062651Z-876257-000000` (G1, 1 passed).

The README's T13k block and the dated notes under T13g's block call these patches B20-S1 to
B20-S7 (file `S1` is B20-S1, and so on); the B20- prefix keeps them apart from T13g's own `S*`
splices. P3-17's dated notes, in the gortyn/phase-3 doc, call the odin three S5, S6 and S7.

- `verifier-predictions-odin.md` is the odin batch's predictions, frozen before the verifier's runs:
  sha256 `d8cefb934658c928c86190c12d8c3b40baa160ade32e7003c9bf1682f745415f`, file mtime
  2026-11-03 22:19:13 PST. Its "Predicted" columns are predictions; the observed verdicts are in
  the close texts and `../evidence/verdicts.jsonl`. The `~/fleet/…` tree and `~/.fleet-toolchain-env`
  it names are the session's working paths on odin.
- `odin-hashes.txt` is each odin-spliced file's sha256 at the head and under its splice.
- `verifier-report-odin.md` is the odin verifier's report, copied from the run archive with its
  two private LAN addresses (lines 30 and 33) replaced by `<odin-lan-address>` (the original's
  sha256 is `5befa9b1bf0176f6d04853bc2d039b2ae271bc55016a1b169c22345eb11c5f7e`). It
  records the batch's environment (`PROXENOS_REQUIRE_SSH_TOOLS=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1`,
  set in the shell, so panoptest's records carry no environment names) and each run's outcome.
- The Mac batch's predictions and its verifier's report (each observed failure recorded as matching
  its prediction) are not checked in; they are kept in the operator's archive with the run
  directories.
- `home/` holds the splice that pins `verdicts --home` (d106def1), which T13k's record does not
  cite; its README names the runs.
