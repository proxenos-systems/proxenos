section: Fixed

- **An empty model list from LM Studio or oMLX no longer removes that engine's models.** It counts as a
  failed check: a request for one of them by name gets a `503` to retry, not a `404`.
