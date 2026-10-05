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

## 2026-10-01: the trigger fired (tmux ships, on `/run`)

The cli-attach change (PR #459) put `tmux` (and `ncurses-term`) in every Unix
guest image, and `proxenos-test-client sandbox attach --tmux` starts its
server in the AVF guest with `-S /run/proxenos-tmux-<session>.sock`: `/run`,
directly, not `TMPDIR=/harness`, so the 2026-09-25 `/harness`
ownership reasoning above stays unrun. The live test
`live_macos_tmux_session_survives_a_dropped_attach` passes there (a session
outlives a dropped attach and is rejoined). So a shipped feature now relies
on `/run` being a writable tmpfs in the AVF guest, which is still not a
property the platform promises; that is the second consumer this item's
trigger named, after the Hermes ControlMaster symlink.

The Linux tiers do not lean on it: the container tier's OCI spec mounts a
`/tmp` tmpfs, which the same PR put in that tier's landlock write set (it had
been read-only under the `/` rule), and the PR gave the Firecracker guest one
(a backend-mounted tmpfs beside `/run/proxenos`, in its landlock RW set), so
on both the client names the server `-L proxenos-<session>` and tmux keeps the
socket in its own 0700 `/tmp/tmux-<uid>/`. That is option 2 above, on
Firecracker; the AVF guest is now the one Unix tier without a writable `/tmp`.
Options 1 and 2 would give it a promised home, at which point the client's AVF
socket path (`tmux_socket_args`) moves with it.

## 2026-10-04: a third consumer, and the trade-off measured (hermes-daily)

Hermes's `execute_code` binds an AF_UNIX socket under `TMPDIR`, and on
`TMPDIR=/harness` (virtio-fs) the `bind()` fails EINVAL: 9 hits in S3. S4's
recipe set `TMPDIR=/run` in its env, which fixed it and showed why `/run`
is not a general answer either (`docs/prds/gortyn/results/hermes-daily.md`
§S2 "Guest facts", §S4 gaps):
- `/run` is mounted `noexec`, so a cargo target dir or build script there
  fails `Permission denied`;
- it is 3.2 GiB, too small for cargo-mutants' tree copies, which then needed
  `TMPDIR=/harness/mutants-tmp` per suite;
- guest exec is root, and root bypasses file modes there, which broke one
  third-party test that expects a permission error.

So the AVF guest offers a socket-capable tmpfs that cannot execute and a
filesystem that can execute but cannot hold a socket. Option 1's `/scratch`
would need to be sized for builds and mounted `exec` to cover both.
