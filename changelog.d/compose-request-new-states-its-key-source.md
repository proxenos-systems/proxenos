section: Changed

- **`mesh-root compose-request --new <petname>` no longer mints keys on its
  own.** Each `--new` takes `--adopt <petname>` (the keys in `--artifacts`;
  missing public files are back-filled) or `--mint <petname>`, and a refused
  run writes no key.
