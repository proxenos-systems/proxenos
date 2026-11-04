section: Security

- **Dependency security refresh: P-256/P-384/P-521 move to RustCrypto 0.14,
  tokio to 1.53.3, zstd to 0.13.4.** This clears RUSTSEC-2026-0385, -0386,
  -0387 on signing keys, -0391, -0398, -0403 and -0410; the Linux folder
  picker drops zbus (RUSTSEC-2026-0370, -0371, -0372).
