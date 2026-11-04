section: Changed

- **`coord-publish publish` now states its baseline and stops at exit 4 when
  a publish revokes.** Pass `--previous <snapshot.bin>` or `--no-previous`; a
  revoking publish needs `--target hosted|self-hosted` and names that
  target's durable step until `--durable-confirmed`.
