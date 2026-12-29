section: Added

- **A sandbox now tells its agent where refusals are written.** Claude Code,
  OpenCode, Pi and Hermes start with a short note: which file to read when SSH or a
  network connection fails, and not to repeat a request that you declined. Recipes
  that your installation already has stay as they are, the built-in ones too. On
  Windows a sandbox has no such files yet, and the note tells the agent to ignore it
  there.
