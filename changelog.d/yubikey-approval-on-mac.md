section: Added

- **A Mac can approve with a YubiKey.** `proxenos-approval enroll --kind
  yubikey_piv` enrolls slot 9c from its attestation. Each ask then shows a
  banner and Apple's PIN dialog naming the request, then waits for a touch.
  Apple's dialog asks again after a wrong PIN, so one ask can use every
  remaining try; three wrong entries block the PIN until it is reset with the
  PUK, outside Proxenos.
