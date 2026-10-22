section: Added

- **A Mac can approve with a YubiKey.** `proxenos-approval enroll --kind
  yubikey_piv` enrolls slot 9c from its attestation. Each ask then shows a
  banner and Apple's PIN dialog naming the request, then waits for a touch.
  Before it shows anything, it checks the token itself: a missing or busy
  YubiKey, a different key in slot 9c, or a blocked PIN fails the ask with
  nothing spent. `enroll` also checks the token against its attestation, and
  refuses an attestation-issuer file that is not DER (export it with `-F der`).
  Apple's dialog asks again after a wrong PIN, so one ask can use every
  remaining try; three wrong entries block the PIN until it is reset with the
  PUK, outside Proxenos.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
