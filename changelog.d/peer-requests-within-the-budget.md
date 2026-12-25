section: Fixed

- **Requests from other machines no longer exceed a backend's concurrency
  budget.** A request takes its place in one step and keeps it while a model
  loads. For as long as a long load lasts, a request past the budget is refused
  as `saturated`; if no other machine can serve the model, the caller gets a 502.
