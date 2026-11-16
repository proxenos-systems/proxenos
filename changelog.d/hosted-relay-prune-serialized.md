section: Fixed

- **A hosted relay no longer installs a snapshot into a slot it has just
  pruned.** Pruning now waits for an install in progress, and an install
  refuses a slot pruned since its early check. Before, it could land there
  and raise that mesh's replay floor from state nothing serves.
