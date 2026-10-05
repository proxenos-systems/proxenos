section: Fixed

- **A hosted-inference or fleet-SSH request that disconnects while its
  grant is checked no longer loses its audit row.** Both checks already
  finished spending a counted grant use after the caller went away, but
  the caller wrote the `grant.allowed` row. A request cancelled while the
  ledger was busy could therefore consume one use with no record. The row
  is now written by the same background task that spends the use (the
  gortyn/6 security Codex review, SC-Q04).
