section: Fixed

- **A Linux sandbox whose creation fails at the final audit write is now torn
  down.** It used to keep running, unlisted to the caller (container and
  Firecracker tiers).
