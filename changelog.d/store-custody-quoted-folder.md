section: Fixed

- **On Windows, the `icacls` commands in the state-directory refusal now quote the folder and
  each grant.** Put your folder in place of `<dir>`; a path with a space then works in `cmd` and
  PowerShell. In PowerShell, first put a backtick before each `$` in the path.
