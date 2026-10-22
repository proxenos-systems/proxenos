section: Added

- **Linux: `proxenos-factor`, the YubiKey PIV approval helper.** It asks for the PIN
  with the desktop's askpass or pinentry, showing the whole approval line, and refuses
  before spending anything when no unlocked desktop session or prompt is in reach.
  `proxenos-factor enroll` enrolls a YubiKey after one PIN entry and one touch prove
  the slot's key. Each ask also posts a desktop notification naming the request, and
  Linux bundles now carry the helper beside `proxd`.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
