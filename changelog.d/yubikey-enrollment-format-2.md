section: Added

- **proxd on a Mac reads a YubiKey PIV enrollment (format 2) and checks it
  against its attestation on every read, but nothing asks with one yet.** An
  older proxd refuses such a file as malformed and keeps using Touch ID. Linux
  and Windows read none: Linux waits for its YubiKey helper, and Windows has
  none this phase. The startup line names each helper by factor kind.
