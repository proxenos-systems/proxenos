section: Security

- **On Linux, a link that a micro-VM sandbox makes or moves in a shared folder cannot lead out of that
  folder.** So a folder or a link cannot be renamed to a place nearer to the top of the share: `mv` copies
  it where it can, `git mv` stops with an error. A link whose target goes up after a name (`a/../b`) is
  refused. Links from before this version, and what you move yourself, stay as they are.
