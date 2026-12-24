# future/0187 — Firecracker cannot carry a non-ASCII env literal

> **Status:** Resolved
> **Kind:** limitation
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). R24 admits a
> literal env value that both command-line readers take whole, including
> non-ASCII text (`José`, `日本語`), and AVF and HCS carry it. This item held
> that Firecracker's command-line loader (linux-loader's `Cmdline`, v0.13.2 in
> Firecracker v1.16.x) accepts only printable ASCII, so `guest_env_literals`
> refused a non-ASCII literal on Firecracker, typed, at create. That was cited,
> never measured; measured on 2026-10-15 it is false for the shipped VMM, and
> the refusal is gone (see the close).
> **First flagged:** PR #468's Codex review (2026-10-01, Q2). The operator ruled
> the early refusal into that PR and a Unicode-capable delivery out of it.
> **Owner:** founder.
> **Resolved:** release-readiness/T7c (2026-10-15) — not a limitation: the shipped Firecracker
> v1.16.2 carries a non-ASCII literal whole, so the refusal was removed (operator ruling) and a
> live arm reads one back in an exec. See the close at the end.

## What the code did (until release-readiness T7c)

- `crates/proxenos-sandbox/src/backend/cmdline.rs`, `guest_env_literals`: after
  R24, the Firecracker shape refuses any non-ASCII character with
  `InvalidLimits`, naming the entry and the code point, never the value.
  Pinned by `firecracker_refuses_a_literal_its_loader_cannot_carry` and by
  the Firecracker arm of `an_admitted_literal_is_one_token_to_both_readers`.

## Options

1. **Encode in transit.** For example, percent- or base64-encode a non-ASCII
   literal in its `proxenos.env.<i>` token, and have the entrypoint decode
   it. This changes the guest protocol on every VM image and needs live-boot
   tests.
2. **Carry literals on the control channel.** Send literals after the
   handshake, as credentials already are (`CredentialEnv`), and keep the
   command line for the boot-critical tokens only.

## Close (release-readiness T7c, 2026-10-15)

The premise did not hold. On odin, the shipped VMM (Firecracker v1.16.2, the
bundle's pinned binary) was driven through the backend's own call sequence:
`machine-config`, `boot-source` with
`proxenos.env.0=GIT_AUTHOR_NAME=<value>`, the read-only rootfs drive, and
`InstanceStart`. For `Jose` (the control), `José` and `日本`, every call
returned 204. The guest kernel printed each token intact in its command
line, beside the `root=/dev/vda ro …` arguments the VMM appends. The same
probe on v1.16.1 (odin, 2026-10-15, the same machine-config, boot-source,
rootfs-drive and InstanceStart sequence) gave the same result. Neither
option above is needed.

Scope of the measurement: the carry is MEASURED on v1.16.1 and v1.16.2 and
PRESUMED for the rest of the `v1.16.` line the daemon accepts (an operator
`firecracker_binary` override), on the same basis as every other feature
of that line. The guard test `non_ascii_carry_is_measured_on_the_pinned_vmm`
pins the bundled release, so a re-pin fails until the live arm is re-run.
If a VMM ever rejected the token, a configure call (boot-source or
InstanceStart) would return non-2xx and create would fail loudly: the VMM
is killed, `sandbox.create_failed` is audited, and the wire says `internal`
(`crates/proxenos-sandbox/src/backend/firecracker.rs:1116-1134`, the
configure step). It would not pass silently.

**2026-12-23, v1.19.0.** The bundle's VMM and the line that the daemon accepts moved
to v1.19. `live_fc_carries_a_non_ascii_env_literal` passed on v1.19.0: an exec in the
guest read `José` and `日本` back whole. So the carry is measured on v1.19.0 and
presumed for the rest of the `v1.19.` line.

By operator ruling (2026-10-15, after the measurement), the Firecracker-only
refusal is removed. Every VM shape now carries what R24 admits, and R24's own
refusals are unchanged. The scope ruled at the session's start, a more legible
refusal, was superseded. The new `InvalidSpec` variant ("invalid sandbox
spec") shipped anyway, for R24, the command-line budget and the mount-path
refusals, which used to read "invalid resource limits" or "feature not
supported". The R24 invariant and CLAUDE.md's headline drop the Firecracker
sentence, with the operator's words.

A recipe-register check (the kickoff's Q6) is moot: there is nothing left to
check.

Pinned by `every_vm_shape_carries_a_non_ascii_literal`, the proptest
`an_admitted_literal_is_one_token_to_both_readers` (its Firecracker ASCII arm
is gone), and the live arm `live_fc_carries_a_non_ascii_env_literal`, which
creates a real Firecracker sandbox with `José` and `日本` literals and reads
both back from an exec. Each was proved to discriminate on odin: with the
refusal spliced back, the unit test, the proptest and the live arm all fail.
The FC live tier on this branch's guest with the v1.16.2 VMM: 8 arms ran
and passed; the egress arm skipped itself (internet-gated,
`PROXENOS_LIVE_INTERNET_TESTS` unset), though nextest counts it a pass.

