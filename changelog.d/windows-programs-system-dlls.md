section: Security

- **On Windows, `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor` no longer
  use a DLL that lies beside them,** as the helper already did not. A copy of Microsoft's C
  runtime (`VCRUNTIME140.dll`) beside them is not enough: install Microsoft's package.
