section: Changed

- **`coord-publish publish` now states its baseline and stops at exit 4 when
  a publish revokes.** Pass `--previous <snapshot.bin>` or `--no-previous`; a
  revoking publish names the boot-file step until `--durable-confirmed`.
  `--voucher <file>` reaches a hosted relay.
