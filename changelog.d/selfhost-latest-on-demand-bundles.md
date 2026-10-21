section: Changed

- **A merge to `main` no longer builds `proxd` bundles.** Run
  `gh workflow run ci.yml --ref main` before `selfhost update --from latest`;
  `latest` installs the newest dispatched build, or an older per-merge one
  while it lasts.
