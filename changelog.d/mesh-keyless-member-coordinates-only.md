section: Security

- **A mesh member with no capability key can now only coordinate.** A seat
  refuses every connection it dials, and closes its live ones when it loses its
  key. Each seat enforces this once it runs this release, so update them all.
