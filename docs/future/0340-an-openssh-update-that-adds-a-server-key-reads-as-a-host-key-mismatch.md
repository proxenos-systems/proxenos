# future/0340 — An OpenSSH update that adds a server key reads as a host key mismatch on every other machine

> **Status:** Open
> **Kind:** hardening
> **Blocking:** None.
> **Trigger:** the first `host key pin mismatch` after an OpenSSH update; or Debian's stable release or Windows itself ships
> OpenSSH 10.6 or newer.
> **Related:** `future/0339` (post-quantum server keys in the broker), `docs/architecture/invariants.md` (the ssh host-key
> pin store)

At the first SSH connection through the mesh, proxd pins the other machine's SSH server keys, all of them as one set. Later
connections must bring exactly that set. One key more is refused like a changed key: "never a per-type merge, never silent
growth" (invariants.md). It fails closed, so this is no hole.

## What happens after such an update

A machine sends every `ssh_host_*_key.pub` file in its key folder, also one that its SSH server does not load. So one new
file is enough:

- Every machine that had pinned it refuses the next connection with `host key pin mismatch for <uuid>.mesh`.
- The message says that the keys differ, how to remove the entry, and when it was pinned. It does not say that the known keys
  are all still there and one was added. The user can't tell an update from an attack, and learns to remove the entry
  without looking.
- The step is done by hand on each of the other machines. A sandbox also has to be started again, since it got its copy of
  the keys when it was made.

Read in the code, not run.

## Which systems add a key

OpenSSH 10.6 brought the server key kind `ssh-mldsa44-ed25519`, and 10.7 a second one, `ssh-mldsa87-p384`. Whether an update
makes such a key is up to each system. All of this is read in the sources on 2026-12-28; no update was run.

| System | On an update | Read in |
|---|---|---|
| Debian stable (trixie, 10.0) | no: RSA, ECDSA and Ed25519 only | `openssh-server.postinst`, branch `trixie` |
| Debian unstable (10.6p2-2) | **yes**, the first new kind, unless `sshd_config` has `HostKey` lines without it | `openssh-server.postinst`; changelog of 1:10.6p1-1 |
| Fedora rawhide (10.6p2) | no: the same three, by a fixed list | `sshd-keygen.target`, `sshd-keygen` |
| macOS | no: the same three, by a fixed list in Apple's own program | `HostKeyManager.swift`, newest published version (354.120.2). macOS 27.2 ships 369.40.4, whose source is not published yet |
| Windows, Microsoft's version on GitHub (10.6) | **yes**, the first new kind: each start of the service runs `ssh-keygen -A`, which makes every missing kind | `wmain_sshd.c`, `ssh-keygen.c`, branch `latestw_all` |
| Windows, the version that comes with it | not read | |

By hand it happens on any system: `ssh-keygen -A` of 10.6 makes one new kind, that of 10.7 both.

## Two ways, none chosen

1. **The refusal says what changed.** It stays a refusal, and names the added, missing and changed keys by kind and
   fingerprint. The trust rule stays as it is. The kinds come from a list of our own and the fingerprints are computed here,
   because a refusal never carries the other machine's bytes. The step by hand on each machine stays. The sandbox's own reply
   can't say more than today, since its text is a fixed set (`future/0214`).
2. **A set that only grew is accepted.** If every pinned key is still there, the new ones are added and logged. No step by
   hand. But the new key is believed only because the other machine's proxd sent it. Today a proxd that somebody has taken
   over can't add a key of its own to what other machines already pinned. With this way it could, and could then
   pose as that machine's SSH server.

The second way changes a trust rule in invariants.md. It goes to the operator by name before any code.
