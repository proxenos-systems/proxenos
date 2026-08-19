# future/0083 — `MAX_INFLIGHT_EGRESS`'s stated sizing basis stopped being true in the same batch

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. 256 is a safe number — it is now conservative rather
> than wrong. What has expired is the *reason* recorded beside it.
> **First flagged:** repo-correctness hardening (2026-08-19) — Groups A and D
> landed the two halves on the same day, and the collision surfaced in the
> integration pass.
> **Owner:** founder

## The two halves

**Group D (M7b)** capped concurrently-served egress connections daemon-wide and
wrote the number's justification beside it
(`crates/proxenos-sandbox/src/egress/mod.rs:93`):

> 256 tunnels cost ~512 descriptors (client + upstream), which leaves headroom
> under a **1024 soft `RLIMIT_NOFILE`** for the SQLite pool, the listeners, and
> the per-sandbox control channels.

**Group A (R3)** made the 9p share plane's fid ceiling mean something by giving
the daemon the descriptor budget that ceiling assumes: `raise_nofile_soft_limit()`
runs at startup before the Firecracker tier is offered, asking for
`NOFILE_TARGET = 4 × MAX_P9_SHARES × P9_MAX_FIDS_PER_CONNECTION` = **65536**,
bounded by the hard limit, best-effort with a WARN naming the number on a host
that cannot get there.

Both are right. Together, the premise under D's number is gone: on any Linux host
that reaches the tier block, the soft limit the comment reasons from is 64× larger
than stated, so "leaves headroom under a 1024 soft limit" no longer describes the
process the constant runs in.

## Why this is a revisit and not a bug

Nothing is broken and nothing needs raising today — a bound that is more
conservative than its rationale is the safe direction, and the egress cap exists
to stop one sandbox's flood from starving the IPC accept loop, which it still
does. D's commit body named its own revisit trigger; that trigger has fired.

What to decide deliberately:

1. Whether 256 is still the number you want, given the real budget. The cap's
   *purpose* (fair share, not descriptor exhaustion) may well argue for keeping
   it exactly where it is — in which case the comment should say that instead.
2. Whether the comment should reference `NOFILE_TARGET` rather than a literal
   1024, so the two constants cannot drift apart silently again.
3. That the raise is Linux-and-tier-conditional: a host without the Firecracker
   tier keeps whatever soft limit it started with, so any coupling between the
   two numbers must not assume 65536.

The cheap correct move is (2) plus a sentence recording the conditionality — the
number itself needs no change until there is a measurement that wants one.
