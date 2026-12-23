section: Fixed

- **On macOS and Linux, a sandbox destroy that takes effect after its time limit is now recorded as a destroy.** The audit
  log showed an unexpected termination, without the destroy's capability and reason. A few late exits still show that
  (`docs/architecture/invariants.md` names them), and Windows is unchanged. Entries already written do not change.
