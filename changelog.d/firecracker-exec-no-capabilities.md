section: Changed

- **Firecracker sandbox processes hold no Linux capabilities.** The guest's
  init drops every capability, the bounding set included, before it serves
  an exec, as the container tier's does. A workload that relied on guest
  root's capabilities (mount, raw sockets, chown) no longer has them.
