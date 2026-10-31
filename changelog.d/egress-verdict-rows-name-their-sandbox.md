section: Security

- **Hosted-inference grant verdicts now name the sandbox that asked.** On a
  seat with `[grants]` armed, each `grant.allowed` and `grant.denied` row for
  a hosted inference request that arrived over a sandbox's inference channel
  carries that sandbox; before, the row named no one, and the sandbox could
  only be inferred from the adjacent `route.decided` row. A request through
  the host loopback listener still names no one, because that listener does
  not authenticate its caller. When a seat's grant set goes stale, each sandbox
  refused now gets its own `grant_set_stale` row per window, for hosted
  inference and SSH signing, instead of one shared row naming whichever sandbox
  was refused first.
