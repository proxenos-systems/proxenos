section: Fixed

- **A seat whose mesh root changed no longer presents the old root's cached
  relay voucher.** At startup proxd skips and removes a cached voucher that
  names another root or does not decode; the refresh task can then fetch one
  for the new root. Root-switch runbooks still clear the cache by hand.
