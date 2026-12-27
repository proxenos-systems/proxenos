section: Fixed

- **A machine whose relay changes tells its coordinator within seconds, not only
  when it reconnects.** Until then other machines looked for it at the old relay. A
  refused entry is now logged as a warning.
