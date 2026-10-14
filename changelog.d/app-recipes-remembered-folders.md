section: Changed

- **Launching a recipe asks for one folder, and remembers it.** The app
  remembers each recipe's workspace folder and keeps the harness's own home,
  with its tools and logins, at `~/.proxenos/recipes/<name>/harness`
  (`%LOCALAPPDATA%\proxenos-recipes\<name>\harness` on Windows).
  Removing a recipe keeps that folder.
