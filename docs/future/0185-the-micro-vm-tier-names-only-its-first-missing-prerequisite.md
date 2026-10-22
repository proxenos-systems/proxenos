# future/0185 — The micro-VM tier names only its first missing prerequisite

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). When the
> Firecracker tier was absent, proxd's startup log and the `unavailable` refusal
> named ONE reason: the first check that failed (`/dev/kvm`, then the
> `firecracker` binary and its version, then the embedded guest image). So a
> seat missing both the VMM and the guest reported only the VMM, and fixing it
> revealed the next on the following restart. Seen on odin's dogfood seat on
> 2026-10-01. Since T7c every check runs and the reason names each one.
> **First flagged:** the Firecracker guest-in-bundles work
> (`ci/firecracker-guest-in-bundles`, 2026-10-01).
> **Trigger:** an operator who misses a second missing prerequisite, or the
> app surfacing the tier's absence reason in its UI.
> **Owner:** founder.
> **Resolved:** release-readiness/T7c (2026-10-15) — every check runs and the ABSENT reason
> names each missing prerequisite, at WARN, with a bundle-first remedy. See the close at the end.

## What the code does

`crates/proxenos-daemon/src/main.rs` decides whether the tier is offered:

```
match (probe_host(&fc_binary), image_ready) {
    (Ok(()), true)  => /* tier OFFERED */,
    (Ok(()), false) => /* ABSENT: embedded Firecracker guest image is empty … */,
    (Err(probe_err), _) => /* ABSENT: {probe_err} */,
}
```

- `probe_host` (`crates/proxenos-sandbox/src/backend/firecracker.rs`) is
  `probe_kvm()?` followed by `probe_binary_version(binary)`. The `?` stops at
  the first failure, so a seat without `/dev/kvm` access never learns whether
  its VMM is right.
- When the probe fails, `image_ready` is not reported at all.
- The same single reason becomes the registry's
  `with_vm_tier_absent_reason`, which is the text of the typed `unavailable`
  refusal a `NativeVm` create gets.

`proxenos-doctor virtualization` does better on the host half: it collects
the `/dev/kvm` and the binary failures and prints both. It cannot see the
embedded guest, though, because that lives in the daemon binary.

## What it costs

On 2026-10-01 odin's dogfood daemon logged `firecracker (micro-VM) tier
ABSENT: firecracker binary not runnable at `firecracker`` on every start.
It was also running a bundle with an empty embedded guest, and nothing said
so. An operator who installed the VMM would have restarted into a second
ABSENT with a different reason. Since 2026-10-01 a Linux bundle carries both
the guest and the VMM, which removes the most common pair. The `/dev/kvm`
plus anything-else case remains, and so does any source-built `proxd`.

## What it would take

1. Run all three checks and keep every failure. That is
   `probe_kvm` and `probe_binary_version` without the `?` short-circuit, plus
   the image check, joined into one reason, for example "…: /dev/kvm not
   usable (…); embedded Firecracker guest image is empty (…)".
2. The reason is free text. It appears in the startup log line and in the
   `unavailable` message, and no append-only reason set covers it. So the
   change is wording plus a test, with no wire or audit decision.
3. `probe_host` is shared with the backend's own construction path, so keep
   its `Result<(), FirecrackerProbeError>` signature. Either add a sibling
   that returns all the failures, or have the daemon call the two halves
   itself.

## Close (release-readiness T7c, 2026-10-15)

Shipped option 1, by the daemon calling the two probe halves itself.
`tier_decision(kvm, binary, image_ready)` (`backend/firecracker.rs`) is pure:
it keeps every failure, numbering them when there is more than one (a reason
may hold "; " itself), and the daemon's startup
calls it with `probe_kvm()`, `probe_binary_version()` and the unpack outcome.
The ABSENT line is a WARN on every arm (operator, 2026-10-15). It says whether
`/dev/kvm` does not exist (new `KvmMissing`) or exists but is not usable (the
`kvm` group remedy). The binary and version remedies now match the doctor's:
a bundle ships the VMM, and a stale override must be unset. The empty-guest
reason leads with the bundle, which embeds the guest. The doctor keeps
lockstep copies of the two shared texts, and on OK it says it cannot see the
guest embedded in proxd.

Deviation: item 3 above did not hold. `probe_host` had one caller, the daemon,
so it was removed rather than kept beside a sibling.

Pinned by `tier_decision_names_every_missing_prerequisite`, over all eight
(kvm × binary × image) combinations, and by the doctor's
`tier_texts_are_the_daemons`. Each was proved to discriminate on odin: the old
short-circuit spliced back fails the table, and a drifted doctor copy fails
the lockstep test. Live on odin, a scratch proxd (its own state and runtime
dirs, never the dogfood seat) with no VMM and an empty embedded guest logged
ONE WARN naming both. The control, with the shipped VMM, named only the guest.
