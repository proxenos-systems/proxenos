section: Added

- **A sandbox now tells its agent where refusals are written.** Claude Code,
  OpenCode, Pi and Hermes start with short instructions: which file to read when SSH or
  a network connection fails, and not to repeat a request that you declined. The recipe
  editor shows them in the section "Agent instructions". You can change the text and the
  install command, or select Off. Recipes that your installation already has do not
  change, the built-in ones included. On Windows, a sandbox does not have such files yet,
  and the instructions tell the agent to ignore them there.
