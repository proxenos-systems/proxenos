section: Fixed

- **Corepack and Yarn 4 now reach allowed hosts from a sandbox.** Sandboxes
  with an egress allow-list also set `NODE_USE_ENV_PROXY=1` and
  `YARN_HTTPS_PROXY`; before, those clients ignored the proxy and failed with
  a DNS error.
