section: Security

- **A deeply nested inference request body no longer aborts proxd.** serde_json
  moves to 1.0.157 (RUSTSEC-2026-0650). A body nested deeply enough, from a
  sandbox, any local client or, with `serve_inference` on, an admitted fleet
  peer, overflowed the stack while it was parsed, stopping the daemon. Now the
  daemon refuses it: a sandbox or local client gets a `400`, and a fleet
  peer's request is refused as malformed.
