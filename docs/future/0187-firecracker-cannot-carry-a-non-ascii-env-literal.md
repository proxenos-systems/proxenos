# future/0187 — Firecracker cannot carry a non-ASCII env literal

> **Status:** Open
> **Kind:** limitation
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). R24 admits a
> literal env value that both command-line readers take whole, including
> non-ASCII text (`José`, `日本語`), and AVF and HCS carry it. Firecracker's
> command-line loader (linux-loader's `Cmdline`, v0.13.2 in Firecracker v1.16.x)
> accepts only printable ASCII. So `guest_env_literals` refuses a non-ASCII
> literal on Firecracker, typed, at create, rather than letting the VMM fail
> later. Such a value can ride a credential or a file instead.
> **First flagged:** PR #468's Codex review (2026-10-01, Q2). The operator ruled
> the early refusal into that PR and a Unicode-capable delivery out of it.
> **Owner:** founder.

## What the code does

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
