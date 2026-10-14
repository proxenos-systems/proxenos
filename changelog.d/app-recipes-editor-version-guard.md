section: Changed

- **The recipe editor covers the remaining CLI-only fields and refuses a
  version mismatch.** It edits SSH destinations, Require virtualized and
  Signing approval, and says that saving re-registers under a new id. Save
  and Enable are refused unless the app and daemon versions match.
