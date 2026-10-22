section: Added

- **`[approval] prefer_factor` picks which enrolled factor an approval asks first.**
  By default Touch ID goes first and a YubiKey is the fallback; the next factor is
  tried only if one fails before its prompt appears. Remove the line before rolling
  back below 0.30.0, which refuses it at startup.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
