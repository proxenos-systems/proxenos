# future/0151 — The AVF guest has no writable tmpfs for sockets and scratch

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; each harness works around it in its own
> recipe. In the macOS AVF guest `/` and `/tmp` are read-only, the seeds set
> `TMPDIR=/harness`, and `/harness` and `/workspace` are virtio-fs — where
> `link()` of a Unix socket fails `EBADF`. So anything that creates a socket
> under a temporary name and links it into place fails: OpenSSH's
> ControlMaster (Hermes's SSH backend, until `81fc5ef9`), and tmux, which
> wants a writable `/tmp`. The only guest tmpfs is `/run` and the 16 MiB
> platform `/run/proxenos`, which is reserved.
> **Trigger:** the next harness that multiplexes ssh or runs tmux (the
> dev-sandbox runbook needs tmux; the sandbox → mesh SSH candidate's
> harnesses will multiplex), or a second recipe carrying its own workaround.
> **Related:** `docs/prds/gortyn/results/hermes-demo.md` §H2 (the probe:
> `link()` fails on both virtio-fs mounts, works on the `/run` and
> `/run/proxenos` tmpfs), `harness-recipes.md` §Hermes Agent (the symlink
> workaround, pinned by
> `hermes_ssh_control_dir_is_a_symlink_into_guest_tmpfs`),
> [future/0011](0011-macos-security-probe-parity.md).

## The Hermes workaround, and why it does not generalize

`81fc5ef9` makes `/harness/hermes-ssh` a symlink to a fresh `/run/hermes-ssh`
on every launch: Hermes computes its ControlPath from `TMPDIR`, a virtio-fs
symlink into `/run` resolves, and `/run` is a writable tmpfs. It works because
guest root may write `/run` on AVF (no in-guest seccomp or landlock). It is
per-harness knowledge baked into one recipe's setup, and it leans on `/run`
being writable, which is not a property the platform promises.

## Options, none chosen

1. **A platform scratch tmpfs**: the guest image bakes an empty `/scratch`
   mount point already; mount a tmpfs there at boot (sized against VM RAM)
   and point `TMPDIR` at it for every recipe, or only for recipes that ask.
   Then `/harness` stays for state that should persist, and sockets and temp
   files land on tmpfs.
2. **A writable `/tmp` tmpfs**: the conventional answer, and what tmux
   expects; the same mechanism as (1) at a different path.
3. **Per-recipe workarounds**: today's state; each harness learns it alone.

Firecracker and the container tier need checking for the same `link()`
behaviour on their share planes (9p; OCI bind) before (1) is scoped to AVF.

## Measured in the subscription dev sandbox (2026-09-25, mac-dev AVF)

From a CLI-launched sandbox of the `claude-code-subscription` recipe
(`harness-recipes.md`):

- Guest root owns what it creates on the virtio-fs `/harness`: `mkdir -m 700`
  shows `0:0 700` in the guest (`dustin:staff 700` on the host), and a `chmod
  600` file shows `0:0 600`. tmux's check that its socket directory is owned by
  the running uid and closed to others should therefore pass under
  `TMUX_TMPDIR=/harness`, and `bind()` already works there (the Hermes probe).
  tmux itself is absent from the guest image, so this is unrun.
- Guest root can `mount -t tmpfs` on the baked `/scratch` (`0:0 700` inside);
  `/tmp` stays read-only.
- Session loss is smaller than the tmux gap suggested: closing the terminal pane
  ends the running `claude`, but attaching again and running `/resume` reopened
  the conversation.

So for tmux the remaining question may be only the binary (`future/0015`, or
the guest image). ControlMaster's `link()` still needs a real tmpfs, so options
1 and 2 above stand for sockets generally.
