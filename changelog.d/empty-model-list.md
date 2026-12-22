section: Fixed

- **An empty model list from LM Studio or oMLX no longer removes that engine's models.** It counts as a
  failed check: requests get a `503` to retry, not a `404`, until the engine lists a model again.
