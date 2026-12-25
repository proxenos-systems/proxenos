section: Fixed

- **Requests from other machines no longer exceed a backend's concurrency
  budget.** A request takes its place in one step and keeps it while a model
  loads. With a budget of 1, a second one during the load now reads `saturated`.
