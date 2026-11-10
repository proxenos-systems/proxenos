section: Changed

- **The mesh no longer falls back to public DNS resolvers.** proxd and the
  relay resolve relay hostnames through the system's nameservers only; while
  those fail, relayed connections wait and direct ones keep working.
