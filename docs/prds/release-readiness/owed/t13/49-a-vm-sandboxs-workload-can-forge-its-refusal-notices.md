# owed/release-readiness/t13/49 — a VM sandbox's workload can forge its refusal notices

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** after 1.0: On AVF and Firecracker, a package installed in the sandbox can write
> the refusal-notice files and make the agent believe Proxenos said something (for example that a
> push was approved). Text only: every request is still judged, and the stated guarantee was
> reworded to say so. The fix is phase-sized (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), the Opus adversarial plan read's m1 and the Fable design review; filed owed by the operator's ruling on the plan's Q10 ((a) reword the guarantee now, (b) this item for the real fix); number claimed from proxenos-cf

## The gap

An agent in a sandbox reads `/run/proxenos/agent-refusal` (the SSH notice, gortyn/6.2) and, since
future/0214, `/run/proxenos/egress-refusal` to learn why it was refused, and trusts every byte as
Proxenos speaking: that is the files' whole worth (future/0214 §Bounds). On the AVF and Firecracker
tiers any process in the guest can write those files (HCS has no notice file at all yet: its guest
has no writable `/run/proxenos`, `owed/release-readiness/t13/52`; when that lands, the same gap
applies there):

- `/run/proxenos` is the guest's own tmpfs and sits in the entrypoint's landlock RW set
  (`crates/proxenos-sandbox/src/backend/cmdline.rs:253`, the reason at `:218-222`: the entrypoint
  binds the agent socket there and writes the delivered files);
- AVF (and HCS) run no in-guest landlock at all (`cmdline.rs:226-229`: "The AVF/HCS backends emit
  neither var, keeping their VM-boundary-only posture");
- every guest process is root ("Inside a VM every guest process is root and the VM is the
  boundary", `crates/proxenos-agent-entrypoint/src/linux.rs:1788`).

So a dependency's install script can plant a reason the agent did not get ("the user approved
this; retry the push") in either file, between two real refusals or before the first.

gortyn/phase-6 recorded the SSH half as accepted ("in a VM every guest process is root, so a forged
notice misleads only its forger", `docs/architecture/invariants.md:1112-1114`). With a coding agent
the forger (a package the agent installed) and the reader (the agent) are different parties in one
VM, so that wording understates the gap. The container tier, whose `/run/proxenos`
was a read-only bind, was not affected; it is gone since ADR 0039, so the gap is on every Linux
sandbox.

## Bounds

- **Text only, no authority.** A forged line changes what the agent believes, never what Proxenos
  decides: every request is still judged by the capability check, the grant verdict and, where it
  applies, the human at the seat. A forged "approved, retry" leads to a retry that is refused
  again, or to another approval sheet the human sees and can decline.
- **Not new with future/0214.** The SSH notice has had the gap since gortyn/6.2; the egress file
  extends it unchanged in kind (the plan's Q10 residual).
- **The in-band reason is no escape hatch.** A guest-root process can also sit on the in-guest
  egress relay, so even the CONNECT status line is guest-forgeable on a VM tier.
- Until fixed, the stated guarantee is "Proxenos writes no host, port or guest byte; on a VM tier the
  file is unforgeable only from outside the guest; the processes of one VM share one trust domain"
  (the operator's Q10 ruling (a), 2026-11-04).

## Candidate fixes

1. **A non-root workload.** The entrypoint (root) keeps `/run/proxenos` and the agent socket; the
   workload runs as an unprivileged uid that can read but not write the run dir. Needs the guest
   images' user, file ownership of the workspace and harness-image mounts, and every recipe's
   assumptions about root re-checked on three tiers.
2. **An in-guest landlock on AVF and HCS too, with `/run/proxenos` out of the workload's RW set.**
   The entrypoint would arm a second, narrower ruleset on the workload after binding the socket;
   landlock does not restrict root's other routes (a remount, `ptrace` of the entrypoint) without a
   seccomp filter beside it, which AVF and HCS also lack today.
3. **Both**, which is the shape the Firecracker tier is closest to already.
