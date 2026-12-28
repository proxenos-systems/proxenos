# owed/release-readiness/t11/08 — a native Linux create rollback that observes no death leaves an ACTIVE row destroy cannot act on, with no wall-clock
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** after 1.0: After two faults at once on the Linux container tier (`pidfd_open`
> fails and the rollback's stop observes no death), the sandbox stays listed active, `destroy`
> returns success without stopping it, and no wall clock runs until proxd restarts; it stays
> confined (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-26 — PR #766's delta review (run 40442790339, findings at native_linux.rs:1125 and :884); arbiter ruling rr-t11-03-8; number claimed by proxenos-cf
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039), and with them the rollback
> without a pidfd that this item describes; pin none the code that had the fault is gone, so
> nothing is left that a test could reach; run none; applies when always

## The gap

Sometimes `NativeLinuxBackend::create`'s pidfd arm does not observe the
init's death:
- the stop is Unconfirmed;
- or the stop finds nothing addressable;
- or the init pid is not positive.

In those cases the t11/03 rollback (`roll_back_unsupervised`) leaves the row
ACTIVE with every dir for the next start's reconcile, by ruling rr-t11-03-5.
Until that start, two things hold.

1. **destroy is a silent no-op.** No `active` entry exists, because the arm
   runs before `create` registers one. So `destroy(id)` takes
   `close_with_stop`'s no-entry branch and returns `Ok` without stopping the
   container or closing the row. The caller's error names the sandbox id and
   says the row stays active, so an operator can find it and try `destroy`.
   That `destroy` reports success while the container may still run. This
   is future/0238's class: no entry, so destroy cannot close.
2. **Its limits are unenforced.** The container has no supervisor, no pidfd
   and no wall-clock, so its `spec.limits.wall_time` is not enforced until
   the next start's reconcile. That could be indefinite, while proxd stays
   up. On a host where `pidfd_open` always fails, every create takes this
   path when its stop is not confirmed.

## Bounds

- Both predate #766. Before #766, every `pidfd_open` failure left this shape:
  the `?` returned with the row ACTIVE and no entry. #766 removes it on an
  observed death, which is the ordinary outcome of the stop.
- The container stays confined (cgroup, namespaces, seccomp, landlock). No
  run becomes unconfined.
- t11/03's remaining probe half would refuse the container tier on a host
  without `pidfd_open`. That removes the repeated trigger in point 2. It
  does not remove the shape for a one-off failure.

## Candidate fixes

- Register a minimal `active` entry (or a pending-stop record) before
  `pidfd_open`, so that `destroy` can address the container through the
  same identity-checked stop.
- Or give `destroy` an entry-less path for an ACTIVE row of this backend: a
  `stop_container` on the row's pid and container root, with the row closed
  only on an observed death.
- Or retry the rollback's stop in the background, bounded, until it observes
  a death or gives up loudly.
