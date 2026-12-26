section: Security

- **A folder whose path holds a link is no longer shared.** `proxd` names the
  link and what it points to; share the folder itself. Links of the system, such
  as `/tmp` on macOS, still work. On Windows every link, junction and mounted
  volume is refused.
