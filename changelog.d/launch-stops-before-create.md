section: Changed

- **A recipe launch whose client goes away before its sandbox is created no
  longer creates it.** This applies to both the direct and the job launch:
  the launch stops and revokes the grants it minted. Before, it created a
  sandbox with no authority that had to be destroyed by hand.
