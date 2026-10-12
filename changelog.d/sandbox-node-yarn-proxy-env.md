section: Fixed

- **Corepack and Yarn 4 now reach allowed hosts from a sandbox.** Sandboxes
  with an egress allow-list also set `NODE_USE_ENV_PROXY=1` and
  `YARN_HTTPS_PROXY` (a recipe's own value wins). On the VM tiers this adds
  92 bytes to the boot command line (seeded `claude-code` shape: 1,120 →
  1,212 of 2,047 bytes; Firecracker 1,441 of 1,952), so a recipe already near
  the limit can now be refused at create.
