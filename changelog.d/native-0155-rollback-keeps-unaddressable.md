section: Fixed

- **A Linux container sandbox whose create fails at its audit write and whose
  stop finds nothing to kill stays tracked.** Its row stays active with its
  supervisor and wall clock, instead of being closed orphaned.
