section: Fixed

- **A container sandbox whose start fails no longer leaves its first process behind.** proxd now
  stops that process and refuses the create. Nothing would have cleaned it up before.
