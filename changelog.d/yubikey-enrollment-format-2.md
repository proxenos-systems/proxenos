section: Added

- **proxd reads a YubiKey PIV enrollment (format 2) and checks it against its
  attestation on every read, but nothing asks with one yet.** An older proxd
  refuses such a file as malformed and keeps using Touch ID. The startup line
  names each helper by factor kind.
