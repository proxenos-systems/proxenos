section: Added

- **A hosted relay caps live connections per source address,** counted
  separately on its snapshot door and its coordinator endpoint.
  `[transport] door_per_source_live_conns` (absent: 4) and
  `coordinator_per_source_live_conns` each refuse a source's next direct
  connection on that endpoint before any handshake; machines behind one
  address share each allowance. SIGUSR1 re-reads both.
