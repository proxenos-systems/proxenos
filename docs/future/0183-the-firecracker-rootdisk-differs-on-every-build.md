# future/0183 — The Firecracker guest rootdisk differs on every build

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Blocking:** **Track release-engineering (T9)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). [As filed;
> superseded by the Resolved line: CI-built bundles never carried the SELinux
> variance, and the entrypoint cause did not reproduce.] Two builds of one
> commit on one machine give the same `vmlinux` but different `rootdisk.ext4`
> bytes, so the guest archive's sha changes on every build. Since 2026-10-01
> every Linux proxd bundle embeds the guest CI builds for that commit. So every
> bundle carries a new archive sha, and a seat re-unpacks ~540 MB into
> `<state_dir>/firecracker-guest/` on every update, even when nothing in the
> guest changed. It also means no CI-built rootdisk can be compared with a doc
> baseline. Measured on Odin: the ONE file that differs is the
> `proxenos-agent-entrypoint` binary itself. File timestamps are already
> normalized, so they are not the cause. (Resolved: the entrypoint did not
> vary when re-measured; the variance was the SELinux label, see below.
> CI-built bundles never varied this way: the per-update re-unpack held only
> for an Odin-built guest.)
> **Resolved:** release-readiness/T9 (2026-10-18) — the measured cause was
> `mkfs.ext4 -d` copying the builder container's SELinux label (per-run
> random MCS categories) into every inode on Odin; `-E no_copy_xattrs` in the
> Firecracker and Windows guest scripts. Proof on Odin: two builds of one
> tree give identical `rootdisk.ext4` (`7fcba271…`) and archive (`b987645f…`)
> with the flag, and differ without it (`45d38e76…` / `1b0f5bf6…`). The
> 2026-10-01 entrypoint difference did not reproduce and has no attributed
> cause. Hosted CI never had the variance (§As measured).
> **First flagged:** the Firecracker guest-in-bundles work
> (`ci/firecracker-guest-in-bundles`, 2026-10-01).
> **Trigger:** a seat where the per-update unpack is a measurable cost (disk
> wear, a slow first start), or the release-engineering byte-honesty question
> for tagged releases (`docs/release-engineering-followups.md`).
> **Owner:** founder.

## What was measured

On Odin (2026-10-01): two `assets/firecracker-guest/build.sh` runs over one
source tree, minutes apart, the second reusing the first's `vmlinux`.

- `rootdisk.ext4`: `ad620ac7…` vs `ab01f520…`, both 486,539,264 bytes.
- `debugfs -R "rdump / …"` of both images, then `diff -rq`: exactly ONE file
  differs, `/usr/sbin/proxenos-agent-entrypoint` (`/sbin` is the usrmerge
  link).
- That entrypoint is 1,503,832 bytes in one image and 1,434,832 in the other,
  and its string tables come out in a different order. So the compile itself
  differs, not just a path or a timestamp inside it.
- `debugfs stat` on the entrypoint, `/sbin/proxenos-init`,
  `/usr/local/bin/node`, `/etc/ssh/ssh_config.d/proxenos.conf` and
  `/etc/hostname` shows ctime, atime, mtime and crtime all at `0x00000001`
  (`SOURCE_DATE_EPOCH=1`) in both images. Timestamps are NOT the cause.
- An earlier pair the same day (round 1: cold build, then warm) also gave the
  same `vmlinux` and different rootdisks. That pair was not diffed per file.

## What the code does

`assets/firecracker-guest/build.sh` aims for reproducibility and lists its
levers in its header:

- the trixie-slim base pinned by digest;
- a deterministic entrypoint build (`-Ccodegen-units=1`, `--remap-path-prefix`);
- a scrub of apt and ldconfig artifacts;
- `mkfs.ext4` with a fixed superblock time (`SOURCE_DATE_EPOCH`), `-U clear`,
  a fixed `hash_seed` and a size rounded to 16 MB.

The image side is already deterministic: the measurement above found every
inode time pinned. The variance enters at step [1/6], the
`cargo build -p proxenos-agent-entrypoint --target x86_64-unknown-linux-musl
--release` that build.sh runs in a fresh `--target-dir` under `$OUT_DIR`. The
header calls that build deterministic (step 1's "Deterministic build" comment:
`-Ccodegen-units=1` plus `--remap-path-prefix`); on Odin it was not, from one
run to the next.

## What it costs

- **Seats.** `firecracker_guest_image::unpack_if_needed` re-unpacks whenever
  the embedded archive's sha differs from the on-disk `.hash`. That means
  every update: about 540 MB written, and a slower first start.
- **Evidence.** The `rootdisk.ext4` baselines in `docs/build/base-image.md`
  are per-capture. A CI rootdisk can only be compared by booting it, never by
  its sha.

## What it would take

*As filed (superseded: §As measured). Step 1's premise, an entrypoint compile
that varies, did not hold; the base image does not share the cause (its tar is
built without xattrs, and two Odin builds are identical).*

1. Find why the entrypoint compile varies. Build it twice by hand with
   build.sh's exact flags and diff the two. Candidates to rule in or out:
   - a build script's output, such as `proxenos-proto`'s generated code;
   - the per-run `--target-dir` path leaking past `--remap-path-prefix`;
   - environment that build.sh does not clear.

   `-Ccodegen-units=1` is already set.
2. Prove the fix: two builds of one commit give byte-identical entrypoints,
   `rootdisk.ext4` files and archive shas.
3. Then re-capture the rootdisk and archive baselines. CI's summary rows
   become stable, and a seat unpacks only when the guest really changed. The
   Linux container's base image uses the same entrypoint recipe, so it likely
   shares the cause. (2026-12-28: that image is no longer built.)

## As measured (release-readiness/T9, 2026-10-17)

- **The entrypoint did not vary.** On Odin, two hand builds with build.sh's
  exact flags at different target-dir paths, and the entrypoints dumped from
  four images, were all `ce5b2a86…`. Why the 2026-10-01 pair differed (by
  69,000 bytes) is not known; it did not reproduce.
- **The rootdisk did vary, from a cause `diff -rq` cannot see.** File data
  and tree were identical; every differing byte sat in the inode tables. Each
  inode carried an in-inode `security.selinux` value such as
  `system_u:object_r:container_file_t:s0:c306,c1022` in one image and
  `…:s0:c511,c684` in the other: podman picks the MCS categories at random
  per container, the builder extracts `/stage` into its labeled overlay, and
  `mkfs.ext4 -d` copies every xattr it finds. `debugfs ea_list` over all
  11,847 paths: 11,843 `security.selinux` and no other xattr name. With `-E
  no_copy_xattrs`, 0. The Windows guest's raw ext4 had the same cause and
  takes the same fix.
- **Hosted CI never had it.** The ubuntu runners have no SELinux; the guest
  in the 0.29.0 close bundle (`237e1bac…`, carved from its `proxd`) has 0
  xattrs, and `guest-image-firecracker` printed archive `d869c867…` in all six
  runs of three commits on 2026-10-16. So the seat cost above held only for
  a seat embedding an Odin-built guest. A CI-built guest still changes when
  an image input changes or when the trixie mirror moved between two cold CI
  builds (`docs/build/base-image.md` §Reproducibility).

