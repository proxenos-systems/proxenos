section: Fixed

- **A Linux container sandbox whose create fails at `pidfd_open` no longer
  runs unsupervised.** The create stops it and closes its row, or, when it
  can't confirm the stop, leaves the row for the next start's reconcile.
