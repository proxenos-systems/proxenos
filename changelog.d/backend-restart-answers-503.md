section: Fixed

- **A restarting backend answers 503 with `Retry-After`, not 404.** While a
  model's backend is known but down (its probe failed on this seat, or a mesh
  peer reports it unreachable), the inference endpoint answers `503` with
  `Retry-After: 60`, so a client that retries 5xx rides out the restart. A
  model that was removed, disabled here, or never registered still answers
  `404`. Each such refusal logs a WARN naming the model and where it is served.
  Requests through an exact model id or the default `proxenos/default` alias
  get the 503; a class alias such as `proxenos/mid` still answers `404` while
  its backend is down.
