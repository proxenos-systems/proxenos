section: Changed

- **A Linux host that cannot confine a container sandbox now refuses the
  create up front.** It returns `unavailable` naming the fix, where it used
  to fail later as `internal`; `proxenos-doctor sandbox` lists the checks.
