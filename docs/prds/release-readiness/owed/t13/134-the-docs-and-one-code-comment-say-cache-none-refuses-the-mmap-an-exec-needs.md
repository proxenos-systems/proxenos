# owed/release-readiness/t13/134 — The docs and one code comment say `cache=none` refuses the mmap an exec needs

> **Status:** Owed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from its G2 splice run; number assigned by the orchestrator

## The gap

Three places give `cache=mmap`'s reason as "`cache=none` refuses mmap", which execve and dlopen need:
the comment above the 9p mount data in `crates/proxenos-agent-entrypoint/src/linux.rs` (:511),
`docs/decisions/0026-writable-host-mounts-across-vm-tiers.md` (:101–103), and
`docs/prds/byzantion/phase-9-writable-workspace.md` (:234–237). On the guest kernel, 6.6.87, that is
wrong for the maps an exec makes, which are private. Read at git.kernel.org stable, tag v6.6.87:
- `fs/9p/vfs_file.c` (sha256 `18ac4ce3804b5425ab0d75c52bda797d2f3412574809f6cb1d8a2927ef978c3c`) :507–509 and :605: without `CACHE_WRITEBACK`, the 9P2000.L file `mmap` returns `generic_file_readonly_mmap`.
- `fs/9p/v9fs.h` (`fb61d920e036428dbe91613a0edb4e6c066783e14671e46c28c6e80c890c5135`) :57–59 and :79: `cache=mmap` (0b101) sets `CACHE_WRITEBACK` (0b100); `cache=none` (0) does not.
- `mm/filemap.c` (`48a4d9ab5d6deacacc8a462d9b2e6ad95a1477524f474a295312005efb6617ea`) :3716–3721: `generic_file_readonly_mmap` refuses only a map with both `VM_SHARED` and `VM_MAYWRITE`.

As diagnosis: the lane's uncited splice G2 (`cache=mmap` to `cache=none` in the mount data, patch
sha256 `ed0b94e317f0de0484692e576de2acec89fd1026235da46c86df51fa816e28e7`, on its own guest rootdisk)
left `live_fc_writable_bind_roundtrip` green on odin, S8 included (panoptest `discriminate` run
`20261208-212525Z-3491505-000000`: 1 run, 1 passed).

## Bounds

- `cache=mmap` is still needed: `cache=none` refuses a writable shared map of a share file
  (`MAP_SHARED` with write access, `mm/filemap.c` :3718), which SQLite in WAL mode (its `-shm` index)
  and a linker writing its output through `mmap` make. Only the stated reason is wrong.
- No live test tells the two modes apart through such a map: no test under `crates/` maps a share file `MAP_SHARED`
  with write access (searched 2026-12-08 for `MAP_SHARED`, `PROT_WRITE`, `-shm`, `journal_mode`; one hit, a host-side path check).
- The sweep (`scripts/prose-grep.sh` over `crates/` and `docs/`, 2026-12-08, for `cache=none`,
  `cache=mmap`, `mmap-exec`, `dlopen`, `S8`) finds the claim in those three places only. Every other
  hit is a dated record true when written (the byzantion/9.4 S8 verdict says `cache=mmap` admits
  execve and dlopen, not that `cache=none` refuses them), a mount option stated correctly, or an
  unrelated id. One dated record contradicts another, not this item's subject: `docs/build/base-image.md` :768–769
  on the 9.4 S8 probe's esbuild, filed as owed/release-readiness/t13/135.
- No hit is edited where this item is filed.

## Candidate fix

Give the three places the real reason: `cache=none` refuses a writable shared map, which workloads on
the share make. ADR 0026 is normative text, so its edit needs the operator's words. A live pin that
maps a share file `MAP_SHARED` with write access would make the reason discriminate.

**Note, 2026-12-22.** The guest kernels that we build are 6.18.70 now (`rr-guest-kernel-618-1`), and the gap
is the same there. Read at git.kernel.org stable, tag v6.18.70, in files equal to those of kernel.org's
tarball:
- `fs/9p/vfs_file.c` (sha256 `675cd7bc661a6c3307a3c59874927aa9caab57d4afc04fd2bcf203dceececcff`) :471–474 and :540: without `CACHE_WRITEBACK`, the 9P2000.L file `mmap_prepare` returns `generic_file_readonly_mmap_prepare`.
- `fs/9p/v9fs.h` (`ab83e6959e49c94cc53507988f4da58315173bb8b5e5f5285f490ed22f078a8d`) :73–75 and :95: the values of `cache=mmap`, `cache=none` and `CACHE_WRITEBACK` are the ones above.
- `mm/filemap.c` (`6863d6fc576fd73e9991cd3bb1dd87a2e5d834c6871b15230fbb19b0c7361592`) :3985–3990: it refuses only a map with both `VM_SHARED` and `VM_MAYWRITE`.

The splice run above was on 6.6.87 and was not repeated.
