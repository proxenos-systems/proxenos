section: Changed

- **Seats now carry their fleet operations on `proxenos/stoa/1`.** Pool views
  and peer audit reads move off `proxenos/a2a/1`, and their audit rows are
  `mesh.stoa_requested` and `mesh.stoa_served`. Upgrade every seat in a mesh
  together: until then, seats on different versions cannot see each other's
  models.
