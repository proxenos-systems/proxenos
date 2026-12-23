section: Fixed

- **An image of the entitlement service always holds its own commit's program.**
  Built after a newer commit on the same machine, an older one could get the
  newer program. If you built images in that order, build them again.
