section: Security

- **A mesh member whose certificate expires is out of the mesh at that
  instant, and a seat stops talking to a coordinator the member list drops.**
  Before, a member whose certificate lapsed after its member list installed
  kept its connections and stayed admitted until a newer list installed or the
  seat restarted, and a seat kept fetching from, and re-feeding, a configured
  coordinator that a newer list had removed. Now a lapsed member's connections
  close and its new ones are refused, the seat logs each lapse, and it logs an
  error naming the remedy when every other member has lapsed: once that
  happens no member list can reach it over the mesh, so the new one is copied
  onto each seat as its snapshot file. A coordinator client parks while its
  coordinator is not a member and comes back when a later list names it.
  A capability envelope signed by a member whose certificate has lapsed is
  refused. When a seat's own certificate lapses, the seat stops authorizing on
  both planes: under the enforcing posture (`on`) its local grant verdicts,
  signing at its own agent door included, are denied
  (`subject_seat_not_member`), and it refuses every envelope addressed to it
  that reaches clause 4 (`audience_mismatch`), until a new member list with a
  fresh certificate installs from its snapshot file.
