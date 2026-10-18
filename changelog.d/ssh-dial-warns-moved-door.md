section: Fixed

- **`proxenos-ssh dial` now warns when the include's `IdentityAgent` door has
  moved.** The line is fixed at `enable` time; if proxd restarts under another
  runtime directory, ssh offers `.mesh` hosts no keys. `dial` names both paths
  and `enable --force --identity-agent` to re-run, or `enable --force` to drop
  the line.
