section: Added

- **A hosted relay can cap live connections per source address.**
  `[transport] per_source_live_conns` refuses a source's next direct
  connection before any handshake; machines behind one address share it.
  SIGUSR1 re-reads it.
