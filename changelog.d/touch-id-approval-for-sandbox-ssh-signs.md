section: Added

- **A sandbox's SSH signature can wait for your Touch ID (macOS).** When
  grant enforcement is `on` and a sandbox may ask
  (`--agent-approval prompt`), a key only a phone-signed allowance covers
  raises a Touch ID sheet instead of a refusal. Enroll once with
  `proxenos-approval enroll`, and again after adding or removing a
  fingerprint.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
