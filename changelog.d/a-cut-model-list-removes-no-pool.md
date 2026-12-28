section: Fixed

- **A provider's cut model list no longer removes pools.** If an
  OpenAI-compatible provider says that its list has more pages, the probe now
  fails and no pool is removed.
