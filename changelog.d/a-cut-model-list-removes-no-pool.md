section: Fixed

- **A model list that says it has more no longer removes pools.** If an
  OpenAI-compatible provider answers `has_more: true`, the probe now fails and no
  pool is removed. Until that provider sends its whole list, its models can't be
  used.
