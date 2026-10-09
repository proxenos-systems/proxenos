section: Changed

- **A connection whose OS identity is not the store's owner is refused
  `unauthenticated`, not `internal`.** proxd's log names the stored and the
  presented identity; the answer names neither.
