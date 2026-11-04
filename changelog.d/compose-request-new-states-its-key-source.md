section: Changed

- **`mesh-root compose-request --new <petname>` no longer mints keys on its
  own.** Each `--new` now takes `--adopt <petname>` (use the keys already in
  `--artifacts`) or `--mint <petname>` (a throwaway seat), and a refused run
  writes no key.
