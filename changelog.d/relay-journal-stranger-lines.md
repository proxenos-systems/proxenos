section: Fixed

- **A stranger's failed connections to a relay's main listener no longer fill
  its journal.** iroh-relay still counts them. A TLS relay's plain-HTTP port can
  still write such a line.
