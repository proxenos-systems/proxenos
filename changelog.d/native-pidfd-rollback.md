section: Fixed

- **A Linux container sandbox whose create fails at `pidfd_open` is stopped
  and closed when proxd can confirm the stop.** Otherwise its row stays
  active for the next start's reconcile.
