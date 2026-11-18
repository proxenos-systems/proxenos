# owed/release-readiness/t4/02 — A unix socket cannot be created on a 9p share
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A tool that binds a unix socket inside a shared workspace on
> Firecracker gets EACCES; the harness home is no longer on a share, so the harness's own sockets
> are not on this path (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — the NativeVm harness-home measurement, Firecracker half (unattended builder)

Measured on odin, 5 of 5 launches: binding a unix-domain socket inside a
Firecracker 9p share fails `listen` with EACCES. The same probe passes on the
guest tmpfs and on the host. The vendored `p9` refuses `mknod` (`future/0049`
§1), which is the likely path, though not traced: a socket bind on 9p becomes
`Tmknod`. Claude Code 2.1.303 created `cc-socks/` and `claude-0/` in a folder
that was both `HOME` and `TMPDIR` in this run, as the seeds make the harness
folder both; which variable it follows was not separated. So if the harness
role were ever bound on `NativeVm`, Claude Code's socket creation would be
attempted on the share. (Corrected 2026-11-17 by the owed triage: that case cannot arise at the pin,
since `7e7447cb`, `crates/proxenos-recipes/src/launch.rs:100-108`. The 9p limit itself was not
re-measured and still applies to a workspace share.)

Its effect on Claude Code itself was not characterized: the measurement ran no
live inference, so `claude -p` timed out against a refusing endpoint in every
arm. Whatever build binds a harness home must keep `TMPDIR` on guest tmpfs, or
prove that every socket user tolerates the refusal. Options: a per-role
`TMPDIR` that the realization sets to a guest tmpfs, or socket support in the
share (a security review).
