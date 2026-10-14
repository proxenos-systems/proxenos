section: Added

- **A recipe launch no longer needs a harness folder.** On the container tier,
  macOS and Windows `container`, proxd keeps one per recipe in
  `~/.proxenos/recipes/<name>/harness` (`%LOCALAPPDATA%\proxenos-recipes` on
  Windows); one sandbox at a time per daemon uses it.
