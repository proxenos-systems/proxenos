section: Fixed

- **A model name longer than 4,096 bytes is refused with a 400.** The inference endpoint and the
  routing dry run no longer route such a name or keep it in the audit log.
