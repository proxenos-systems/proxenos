section: Fixed

- **A Linux container sandbox whose create fails at `pidfd_open` no longer
  keeps running.** The create stops the container and closes its row instead
  of leaving it unsupervised until the next start.
