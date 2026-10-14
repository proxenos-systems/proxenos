section: Added

- **A recipe launch no longer asks for a harness folder.** On the Linux
  container tier, macOS and Windows `container`, proxd keeps one per recipe in
  `~/.proxenos/recipes/<name>/harness` (`%LOCALAPPDATA%\proxenos-recipes` on
  Windows). The workspace is still required.
