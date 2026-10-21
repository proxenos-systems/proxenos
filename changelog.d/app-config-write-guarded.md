section: Fixed

- **Two running copies of the app can no longer overwrite each other's
  config.toml edits.** A relay-selection save made against an older file
  is refused and asks for a review; every app write now replaces the file
  whole.
