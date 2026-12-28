# future/0050 — gVisor / `runsc` as a middle isolation tier

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking; the strong-isolation sketch's option C carried
> forward — a user-space-kernel middle rung between the youki container and
> the Firecracker tier. Trigger: a KVM-less deployment demanding
> stronger-than-container isolation.
> **Note:** Recorded at the byzantion/phase-8 kickoff, 2026-07-16 — carrying
> forward the strong-isolation sketch's own "keep documented" recommendation.
> (Original Severity:) Optional hardening; no known demand.
> **Trigger:** a KVM-less deployment (CI runners, nested virt, locked-down
> hosts) demanding stronger-than-container isolation — the one constituency
> neither existing Linux tier serves (the youki container needs no KVM but
> shares the kernel; the Firecracker tier needs `/dev/kvm`).

gVisor's user-space kernel shrinks (does not remove) the host-kernel attack
surface — a *middle* tier, not separate-kernel parity (the
`strong-isolation-linux-microvm.md` option-C verdict, reaffirmed in ADR
0023's alternatives). If built: it is an OCI runtime swap (youki → runsc)
beneath the existing container tier's spec, plus a Go toolchain dependency
and syscall-compat caveats to review. The tier-floor model (phase-8's
isolation-tier contract) accommodates a third rung without wire changes —
`SandboxKindRequest` values are append-only.

*2026-12-28: written before [ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md).
The container tier that this item calls existing is gone; gVisor would be a second kind
of sandbox beside the virtual machine.*

**Before it ships,** a recipe must be able to name the kinds of sandbox it allows, so
that an edit cannot quietly move one from a virtual machine to this tier
([`0268`](./0268-key-per-sandbox-names-by-a-stable-recipe-id.md), §Scope added 2026-10-18).
