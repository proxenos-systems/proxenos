section: Fixed

- **A hosted relay no longer installs a snapshot into a slot it has just
  pruned.** Pruning now leaves a slot alone while an install there is in
  progress, removing it on a later pass, and an install refuses a slot pruned
  since its early check. Before, it could land there and raise that mesh's
  replay floor from state nothing serves.
