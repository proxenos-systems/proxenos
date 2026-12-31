section: Fixed

- **A program in a Linux sandbox can watch files for changes** (inotify). The
  sandbox refused that before: `tail -f` fell back to polling, and OpenCode 2
  waited without end. A tool is not told about a new file that you put into a
  shared folder from outside the sandbox.
