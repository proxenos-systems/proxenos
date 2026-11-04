section: Added

- **A sandboxed agent can now see why it was refused.** A refused egress
  CONNECT names its reason (`403 Forbidden (proxenos: <reason>; why:
  /run/proxenos/egress-refusal)`), that file keeps one line per host group and
  reason, never a host, and every key the sandbox's SSH agent lists points at
  `/run/proxenos/agent-refusal`.
