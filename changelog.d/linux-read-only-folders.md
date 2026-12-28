section: Added

- **On Linux, a sandbox can be given a folder read-only.** It can read what is in it, and proxd
  refuses every change. Before, only a writable folder could be shared. If a sandbox gets the
  same files through a second, writable folder too, it can change them there.
