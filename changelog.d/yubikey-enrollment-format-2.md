section: Added

- **proxd reads a YubiKey PIV enrollment (format 2) and checks it against its
  attestation on every read.** On Linux the `proxenos-factor` helper serves it,
  and on a Mac `proxenos-approval` does; Windows reads none this phase. An older
  proxd refuses such a file as malformed; on a Mac it keeps using Touch ID. The
  startup line names each helper by factor kind.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
