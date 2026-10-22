section: Added

- **A wrong YubiKey PIN ends the ask and spends its use.** Once the key is
  ready and the prompt is shown, the ask counts as answered: on Linux the
  prompt is not shown again, so one ask uses at most one PIN retry.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
