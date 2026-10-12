section: Changed

- **A daemon start no longer rewrites stored seeded recipes.** A new default
  reaches fresh installs and new registrations only. An install that ran any
  0.27.1–0.29.x build already holds exact GitHub hosts; an older one keeps
  `*.github.com` until it upgrades through 0.29.x or re-registers its seeds.
