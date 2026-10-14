section: Added

- **A Mac can approve with a YubiKey.** `proxenos-approval enroll --kind
  yubikey_piv` enrolls slot 9c from its attestation. Each ask then shows a
  banner and Apple's PIN dialog naming the request, then waits for a touch.
