# future/0222 — Client proxy env rides the kernel cmdline budget

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking a release. Every VM-tier sandbox with an egress
> allow-list carries `NODE_USE_ENV_PROXY=1` and `YARN_HTTPS_PROXY` on its guest
> kernel command line (release-readiness F3), which costs 92 bytes of a budget
> the recipe's own env literals share (`future/0144`). A recipe that already
> sits within 92 bytes of its tier's ceiling is now refused at create.
> **Trigger:** a recipe refused at create for the command-line budget, or the
> next variable that has to reach every egress sandbox.
> **Related:** [`0144`](0144-a-guest-kernel-command-line-past-2048-bytes-loses-its-mount-tokens.md)
> (the budget itself); [`0093`](0093-seeded-egress-allowlist.md) (where the
> two variables were found missing).

## What is there

`crates/proxenos-sandbox/src/backend/cmdline.rs` (`guest_env_literals`) appends
the two variables beside the `http(s)_proxy` and `NO_PROXY` pairs whenever the
egress channel is wired, unless the recipe sets the name itself. They are
needed: without them corepack (Node's built-in `fetch`) and Yarn 4 ignore the
proxy and fail as a DNS error in a guest with no network (measured, live AVF,
2026-10-12; two splices of the injection each failed the node smoke case).

Measured on the seeded `claude-code` shape (2026-10-12, `guest_kernel_cmdline`
with the injection on and spliced off):

| tier | before | after | ceiling |
|---|---|---|---|
| macOS (AVF) | 1,120 | 1,212 | 2,047 |
| Firecracker | 1,349 | 1,441 | 1,952 |
| Windows (HCS) | 1,103 | 1,195 | 2,047 |

The seeded recipes keep at least 511 bytes of headroom. A registered recipe
with many env literals (or long values) has less.

## Why not gate it

Whether a sandbox will run Node is not known at create, so "inject only for
Node" has no input to decide on.

## The option

Move the client-proxy variables (and, possibly, the whole proxy set) off the
command line into the post-handshake control frame that already delivers
`CredentialEnv`, so they cost no command-line bytes. That frame reaches every
VM tier before the channel is exposed to `exec_in`; the entrypoint would set
them in its own environment before any exec. It is a design change: the
entrypoint's env assembly, the frame's tag, and the container tier's twin (the
OCI spec env, which has no such budget) all need deciding together.
