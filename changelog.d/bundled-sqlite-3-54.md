section: Security

- **The bundled SQLite is 3.54.1.** It was 3.46.0. The new one has the fix for
  RUSTSEC-2026-0459, which until now was an accepted risk. Existing databases are
  opened as they are.
