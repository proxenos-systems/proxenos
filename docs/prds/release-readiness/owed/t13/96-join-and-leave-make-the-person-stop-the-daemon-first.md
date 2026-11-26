# owed/release-readiness/t13/96 — Join and leave make the person stop the daemon first

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** No (the arbiter's default; not an operator ruling, and the
> operator may set it): it does not block public release. (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-15 — proxenos-cf, on the operator's ruling rr-join-e-1 (relayed by
> rr-arbiter-session); number assigned by proxenos-cf

## The limit

On 2026-11-15 the operator picked E1 for the seat's join step, with E2 planned after it
(paraphrased). The pick sits among the PROPOSED exclusion options in the join-ceremony design's
base contract (its PRD on the join design branch at `694fe653`, §What the machine does with
what it receives, choice E).

- Under E1, join, leave and daemon startup share one exclusion over the state directory. Join
  and leave refuse while the daemon runs, so the person stops the daemon, runs the command,
  then starts the daemon again.
- E2 is the form the operator wants later: the command coordinates a shutdown with the running
  daemon, waits for it to stop, then takes the same exclusion. The PRD lists it as a direction,
  not approval-ready. It needs a shutdown protocol and each platform's service-manager
  behaviour (launchd, systemd, the Windows seat task), which nobody has designed.

What it costs meanwhile (not measured): one manual stop and start per join or leave, and a
refusal that has to say how to stop the daemon on each platform. No command silently stops a
running seat, and none switches a live root.

## What is owed

A plan with its Warrant, as UX work, covering:
- how the command asks the running daemon to stop, and confirms that it has, on each platform
  and under each service manager;
- how it keeps a service manager from restarting the daemon mid-operation;
- how it restarts the daemon afterwards, or says that it will not;
- what an older daemon that does not take part in the exclusion means.

The plan keeps E1's single exclusion and its refusal-before-mutation unchanged; E2 only removes
the manual steps. Close with pins proved to discriminate: on each platform, a join or leave run
against a running daemon stops it, completes under the exclusion, and leaves no restart in the
middle.

## Related

- The join-ceremony design's base contract, choice E (E1 picked, E2 a direction).
- The seat's join step, J2, which builds E1.
- `owed/release-readiness/t13/93` (a rebuilt mesh is leave, then join, on every machine), which
  this makes two manual daemon stops per machine.
