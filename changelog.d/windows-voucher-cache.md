section: Security

- **On Windows, `proxd` closes its cached relay voucher to other accounts.** A file that they
  could open is replaced at the next start, and the log says so. A copy that an earlier write
  left behind is removed.
