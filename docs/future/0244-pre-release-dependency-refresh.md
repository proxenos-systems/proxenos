# future/0244 — Pre-release dependency refresh

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md). Every pinned, vendored and
> lagging dependency this note lists gets its bump before the public
> release (operator direction 2026-10-12, relayed by the release-readiness
> coordinator), but
> not in the T9 advisory wave unless an advisory forces it.
> **Trigger:** the release-readiness RELEASE gate, or an advisory that forces
> one of these bumps earlier.
> **Related:** `deny.toml` `[advisories]` (the masks each bump would clear);
> `docs/release-engineering-followups.md` (the advisory-posture item and its
> per-entry table); `docs/architecture/invariants.md` (the libcontainer and
> arcbox-vz pin reviews); `future/0121`, `future/0157` (iroh);
> `future/0172` (vendored crates are invisible to cargo-deny).

Filed by release-readiness T9 (2026-10-12). The T9 advisory re-disposition
bumped no pin or version req. It cleared two advisories by a lockfile
update inside existing version reqs (`wayland-scanner` 0.31.11 dropped
quick-xml 0.37), and, on the operator's ruling, five more by `tauri-utils`
2.10.1 (urlpattern ^0.6 dropped rust-unic). The rest stay masked, each mask
with a reason. This item lists what the pre-release refresh owes, and what
each bump would clear.

## Candidates

Versions checked against crates.io on 2026-10-12. The "clears" column comes
from `cargo deny check advisories` with an empty ignore list (cargo-deny
0.19.8, advisory-db `57dcc0f2`) and from each upstream release's dependency
list. Re-check both at the refresh.

| Crate | Now | Target | Review it needs | Clears | Ties |
|---|---|---|---|---|---|
| `iroh` (vendored, patched) | `=1.2.0`, `third_party/iroh` | 1.3.0 | re-vendor + the part-A patch check both ways (`future/0121`); manual advisory check (`future/0172`) | nothing: 1.3.0 keeps `netwatch ^0.19.3`, so `paste` (RUSTSEC-2024-0436) stays | `future/0121` part A; `future/0157` (1.3.0 makes the per-peer send non-blocking, n0-computer/iroh#4512) |
| `libcontainer` + `libcgroups` | `=0.6.0` | 0.7.0 | the security review in `invariants.md` §Sandboxing (the `=0.6.0` pin bullet); the Linux remote gate | RUSTSEC-2024-0437 (0.7.0 takes `rust-criu ^0.6.1`, which pins `protobuf =3.7.2`, the patched release). NOT RUSTSEC-2024-0436: 0.7.0 keeps `netlink-packet-core ^0.8.1` | the 2026-10-05 deferral (PRD §Decisions) |
| `arcbox-vz` (vendored, patched) | `=0.1.6`, `third_party/arcbox-vz` | not an upstream bump: `future/0324` recommends replacing the vendor with `objc2-virtualization` 0.3.2 + a wrapper of ours (upstream 0.10.x dropped the host-side listener). The normative invariants.md bullet still says TEMPORARY / bump upstream; its amendment is the operator's — ruled at the filing (arbiter entry rr-avf-binding-spike-4): the bullet stands as written until the port's plan rewrites it | the security review in `invariants.md` (the `=0.1.6` pin bullet); the "does upstream carry the fixes" check is moot because the target is not upstream at all (`future/0324`), not because upstream lacks the fixes: it pruned the listener (so the backlog fix has no object there) but still stops VMs through its Swift shim, where queue affinity is inherent; manual advisory check until the port | none masked | `third_party/arcbox-vz-queue-affinity.patch`; `future/0324` (the binding decision); `future/0323` (the console-pipe leak the port removes) |
| `p9` (vendored, patched) | 0.3.2, `third_party/p9` | 0.3.2 is still the newest (2024-11-26) | re-check only | none masked | `third_party/p9-server-hardening.patch` |
| Tauri family | `tauri` 2.12.5, `wry` 0.57.1, `tao` 0.37.2, `tauri-plugin-updater` 2.14.1 (#791, forced by GHSA-m665-v7pm-7grj), `tauri-plugin-dialog` 2.8.3, `tauri-plugin-process` 2.4.0 (#791, to match npm's minor), `tauri-plugin-fs` 2.7.1 (required by that dialog) | the newest 2.x at the refresh | a reviewed `cargo update` (the edge rule in the follow-ups doc); the app lanes | nothing masked: `tauri-utils` 2.10.1 already cleared RUSTSEC-2025-{0075,0080,0081,0098,0100} in T9 (operator ruling 2026-10-12) | GTK3 (RUSTSEC-2024-0370 via `glib-macros`/`gtk3-macros` 0.18) clears only when wry leaves gtk-rs 0.18. #791 cleared the duplicates the `tauri-utils` 2.10.1 move left, except syn 2/3 and synstructure 0.13/0.14, which unify only when the syn-2 ecosystem moves (syn 3 arrives through urlpattern 0.6's icu derives and `cssparser-macros` 0.7). Moving a Tauri crate past npm's minor, or npm past Rust's, stops `tauri build` on any host with npm, while CI's own build passes (`owed/release-readiness/t9/27`), so move both sides together. This refresh's `cargo update` re-rolls #791's five hand-rebound edges (listed in the follow-ups doc); rebind them again |
| `rsa` (via `ssh-key`) | `rsa` 0.9.10, `ssh-key` 0.6.7 | no patched release; `rsa` 0.10.0-rc.19 (crates.io newest, 2026-10-13), `ssh-key` 0.7.0-rc | the broker's verification path | RUSTSEC-2023-0071 once a patched `rsa` exists | the broker verifies host-key signatures only |
| `netwatch` (via iroh) | 0.19.3 (newest) | a release on `netlink-packet-core` ≥ 0.9 | none of ours | RUSTSEC-2024-0436, once `libcontainer` also moves off `netlink-packet-core` 0.8 (0.9.0 drops `paste`) | `iroh` row |

## What done means

Each row is bumped or carries a new written reason, and `deny.toml`'s mask
set and the follow-ups table are re-dispositioned on the bumped tree.
