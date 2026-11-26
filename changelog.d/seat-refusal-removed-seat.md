section: Changed

- **A seat removed from a mesh now sees its old peers time out over a relay,**
  where it used to see them refuse it, and backs off its redials to them. If
  it was connected when it was removed, its mesh status keeps showing that
  those peers revoked it; if it was offline then, or has restarted since, it
  shows them as it would offline peers (owed t8/14). Direct dials still show
  the refusal.
