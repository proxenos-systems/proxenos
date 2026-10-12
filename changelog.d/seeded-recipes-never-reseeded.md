section: Changed

- **A daemon start no longer rewrites stored seeded recipes.** A new default
  reaches fresh installs and new registrations only. An install that ran any
  0.27.1–0.29.x build already holds today's seeded rows. One that never did
  keeps its older rows: from before 0.20.0, the seeded `claude-code`, `pi`
  and `opencode` stay at the container tier instead of the VM floor; from
  before 0.23.0, Pi keeps its one pinned model instead of listing the
  broker's models; from before 0.27.1, the seeded rows keep `*.github.com`.
  Only the last is named at startup (a WARN). For any of them, upgrade
  through 0.29.x first, or remove and re-register the seeded recipes.
