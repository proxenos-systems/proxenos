# owed/release-readiness/t4/01 — The 9p tuning arm for a harness home is unmeasured
> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A Linux virtualized-tier user with a metadata-heavy tree on a shared
> workspace waits longer (the item's measured 9p lookups); nothing breaks, and `future/0049`'s
> trigger has not fired (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — the NativeVm harness-home measurement, Firecracker half (unattended builder)

The Firecracker half of the `future/0141` §Deferred NativeVm measurement found
that a harness HOME on the 9p share meets the numbers of `future/0049` §2's
metadata clause: a Node stat walk of an installed HOME (~21k entries) took
40.2 s (705× native), and every `pi --version` start took 13.6 s (45×).
0049 makes in-9p tuning the step that must be shown insufficient before the
trigger fires. Tuning was out of scope for a no-product-change measurement:
the guest's mount data is fixed in `proxenos-agent-entrypoint/src/linux.rs`
(`cache=mmap`, `msize=1048576`), and the guest exec cannot remount.

Measured facts the tuning arm starts from:
- The server negotiates `msize` down to 65560, so the guest's 1 MiB request
  never takes effect.
- `cache=mmap` keeps no dentry or attribute cache, so every path lookup
  walks the server. That matches the cost of Node's module resolution
  (13.6 s for every pi start, not only the first).

Candidate arms, each a scratch splice measured against the same scripts
(`docs/prds/release-readiness/results/transcripts/NativeVm-HH-FC/method/`):
the server-side `msize` ceiling; `cache=loose` or `fscache` for a HARNESS share
only (the coherence cost a host-edited workspace would pay matters less for a
home nothing else edits); per-share concurrency. The result decides between
"tune, then bind" and "keep tmpfs" for the Firecracker tier.

*Corrected 2026-11-17 by the owed triage.* The harness-home half of this is superseded: since
`7e7447cb` the Firecracker harness role is the recipe's harness image (guest tmpfs without the
writable axis) and a supplied harness path is refused (`crates/proxenos-recipes/src/launch.rs:100-108`),
so no harness home is bound on a share and the "tune, then bind" or "keep tmpfs" decision no longer
arises. What stays owed is the tuning arm for the workspace share, which keeps its live 9p share
(`docs/future/0141-a-recipe-launch-asks-for-two-folders.md`, "Direction after this measurement").
