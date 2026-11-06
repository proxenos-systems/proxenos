section: Changed

- **`coord-publish publish` now states its baseline and stops at exit 4 when
  a publish revokes.** Pass `--previous` (the snapshot agora's boot file
  holds) or `--no-previous`; a revoking publish needs `--target
  hosted|self-hosted` and names its durable step until `--durable-confirmed`.
