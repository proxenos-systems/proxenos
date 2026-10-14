section: Added

- **proxd reads a YubiKey PIV enrollment (format 2) and checks it against its
  attestation on every read.** On Linux the `proxenos-factor` helper beside
  proxd serves it; a Mac reads it but nothing asks with it yet, and Windows
  reads none. An older proxd refuses such a file as malformed.
