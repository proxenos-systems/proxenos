section: Fixed

- **A `*.` egress destination no longer matches malformed names.** A CONNECT
  host such as `.github.com` or `x..github.com` is refused like any name outside
  the policy, instead of matching `*.github.com`.
