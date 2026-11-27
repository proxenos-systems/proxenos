section: Changed

- **A seat removed from a mesh now sees its old peers time out over a relay,**
  where it used to see them refuse it, and backs off its redials to them. Its
  mesh status shows that those peers revoked it only if their closing of its
  connections reached it; when that close is lost, as on the fleet's own
  removal test, or when the seat was offline then or has restarted since, it
  shows them as it would offline peers, with no sign that it was removed
  (owed t8/14). Direct dials still show the refusal.
