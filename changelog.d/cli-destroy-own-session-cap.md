section: Fixed

- **`sandbox destroy` and `sandbox signal` no longer need `--lifecycle-cap`.**
  They use the calling session's own owner capability, so a sandbox left
  running by an exited `recipe launch` can be ended from the CLI instead of
  only from the app. An explicit `--lifecycle-cap` still works as before.
