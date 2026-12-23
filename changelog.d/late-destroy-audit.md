section: Fixed

- **A sandbox destroy that takes effect after its time limit is now recorded as
  a destroy.** The audit log showed an unexpected termination, without the
  destroy's capability and reason. Entries already written do not change.
