# future/0279 — A decisive probe for the AppArmor userns restriction

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), and with it the
> label that this probe was to replace. A micro-VM needs no user namespace of proxd. The text
> below is as it was filed.
> **Kind:** deferred-refinement
> **Blocking:** Nothing. On a host with
> `kernel.apparmor_restrict_unprivileged_userns=1`, T7d labels a failed
> container create with a hedged "likely cause", because the sysctl cannot
> show whether an AppArmor profile for proxd lifts it. Filed from
> release-readiness T7d on the operator's ruling of 2026-10-15 (paraphrased:
> option B now, plus a future for the decisive probe).
> **Trigger:** an Ubuntu 24.04 cloud-image VM on odin (KVM) to measure the
> premise on; or `docs/future/0278` (the packaged profile) proving
> insufficient for unpackaged runs.
> **Owner:** founder

## What it would do

At startup, test a user namespace from proxd's own AppArmor context. The
probe:
- forks with a `pre_exec` (no exec, so the child keeps proxd's profile);
- creates a user namespace;
- exercises a capability inside it (a tmpfs mount, say).

The R6a row would then become an ordinary typed refusal, and the hedged label
(`host_posture::apparmor_likely_cause`) would go.

## Not known

- **The premise:** under the restriction, `unshare(CLONE_NEWUSER)` succeeds and
  the namespace is confined to a profile that denies capabilities. So a probe
  that only calls `unshare` would read "works". This is Ubuntu's documented
  behaviour as understood here; it is unmeasured.
- **The cost of the fork:** a fork without exec from a threaded proxd needs an
  `unsafe` `pre_exec` limited to async-signal-safe calls.
