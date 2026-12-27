section: Security

- **Revoking a `SandboxExec` capability, or its expiry, now ends a terminal that
  is already open with it.** Before, the terminal stayed usable until its client
  left. A command already running is not stopped; destroy the sandbox for that.
