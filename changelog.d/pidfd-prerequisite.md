section: Fixed

- **A Linux host that blocks `pidfd_open` is now refused container sandboxes up
  front, with the fix.** `proxenos-doctor` reports the pidfd checks for both tiers.
