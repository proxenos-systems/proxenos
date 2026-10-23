# proxenos-piv-attestation

The YubiKey PIV attestation decode (gortyn/phase-7, decision 18): ONE
function, `decode`, from an attestation leaf's DER to the slot's public key,
the slot, the token's serial and its firmware (refusing any slot policy but
PIN ALWAYS + touch ALWAYS), plus the ONE refusal predicate, `check` (firmware
at least 5.3, slot 9c; D1, ruled 2026-10-13).

Three callers share it, so one private extension format has one reader: the
daemon's enrollment read (`proxenos-daemon`, on every read of a format-2
file), the Linux helper's `enroll` (`proxenos-factor`, gortyn/7.2a) and the
Mac helper's `enroll` through `proxenos-factor-ffi` (gortyn/7.2b).

- **One dependency**, RustCrypto's `x509-cert` (strict DER; chosen over
  `x509-parser`, operator ruling 2026-10-13). proxd's default `mesh` build
  already links its `der` 0.8 / `spki` 0.8 / `const-oid` 0.10, so it adds
  three crates there (itself, `flagset`, the build-time `der_derive`); the
  mesh-less `--no-default-features` proxd gains six, those three and the
  `der` / `spki` / `const-oid` stack.
  No Proxenos crate, so the helpers link it without the grant plane. No
  `unsafe`.
- **No signature or chain verification** — deferred (`docs/future/0242`). A
  leaf whose bytes were edited decodes like a real one; the tests' forged
  arms are exactly such splices.
- **Vectors:** `tests/vectors/attestation-g5-v1.json`, the two real 9c leaves
  and their f9 issuers that gortyn/7.0's G5 read (fw 5.8.0 and 5.7.1), with
  the values the APDUs read beside them.
- **Cost:** about 1.4 µs per decode (release, mac-dev, 2026-10-13; the
  ignored `decode_cost` test), so the daemon decodes on every read with no
  cache.
