# future/0244 — Pre-release dependency refresh

> **Status:** Resolved
> **Resolved:** release-readiness (2026-12-28) — every row below is updated or says why not, the last two with #1166 (the
> dialog plugin) and the move to `ssh-key` 0.7.1. The masks were judged again on the updated tree: RUSTSEC-2023-0071 and
> RUSTSEC-2026-0387 are out, RUSTSEC-2026-0620 and RUSTSEC-2026-0543 stay as accepted risks (the advisory table in
> `docs/release-engineering-followups.md`). What is left of RUSTSEC-2026-0620 is `owed/release-readiness/t9/142`.
> *(Note, 2026-12-31: the acceptance of RUSTSEC-2026-0620 ended on 2026-12-30, rr-operator-3628: the advisory names
> `curve25519-dalek` 4.1.4 as fixed. `t9/142` keeps only the move to `ed25519-dalek` 3.)*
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
> `objc2-virtualization` pin reviews); `future/0121`, `future/0157` (iroh);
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
| `iroh` | registry `1.7.0` since 2026-12-15; `1.4.1` when this row was written (a caret floor; the vendor and the `=1.2.0` pin dropped 2026-11-05, record T13n) | done: 1.4.0/1.4.1 carry the part-A dedup (n0-computer/iroh#4551) | the transport review: the spin repro both ways, the lock diffed by edges, the 1.2↔1.4.1 interop matrix (T13n); advisories now automatic (`future/0172`) | nothing alone: 1.4.1 kept `netwatch ^0.19.3`; with 1.7.0 `netwatch` is off `paste`, and only `libcontainer` still brought it (RUSTSEC-2024-0436), until ADR 0039 | `future/0121` part A (closed); `future/0157` stays open (1.4.1 carries #4512, but the stall's cause is unconfirmed) |
| `libcontainer` + `libcgroups` | `=0.7.0` (2026-12-23, `owed/release-readiness/t7/03`) | done: 0.7.0; since 2026-12-27 both are out of the workspace with the container backend (ADR 0039), so there is no later bump | the security review in `invariants.md` §Sandboxing (the pin bullet); the Linux remote gate | RUSTSEC-2024-0437 (0.7.0 takes `rust-criu ^0.6.1`, which pins `protobuf =3.7.2`, the patched release). NOT RUSTSEC-2024-0436: 0.7.0 keeps `netlink-packet-core ^0.8.1` | the 2026-10-05 deferral (PRD §Decisions) |
| `objc2-virtualization` (with the `objc2` family) | `=0.3.2`, reached through `proxenos-avf` only | not a bump target here: it replaced the vendored `arcbox-vz` 0.1.6 under `future/0324` (closed by #796). Its `frameworks v0.4.0` milestone carries a breaking `define_class!` ivars change (one site in the crate) | the security review in `invariants.md` (the `objc2-virtualization` bullet): re-read every generated method the crate calls against the SDK header, re-run the live AVF suite and the leak pin. `cargo deny` sees the registry dependency, so no manual advisory check | none masked | `future/0324` (the binding decision); `future/0323` (the console-pipe leak the port removed) |
| `p9` (vendored, patched) | 0.3.2, `third_party/p9` | 0.3.2 is still the newest (2024-11-26) | re-check only | none masked | `third_party/p9-server-hardening.patch` |
| Tauri family | `tauri` 2.13.1, `wry` 0.58.2, `tao` 0.38.0 (2026-12-26, forced by RUSTSEC-2024-0429 in `glib` 0.18), `tauri-plugin-updater` 2.14.1 (#791, forced by GHSA-m665-v7pm-7grj), `tauri-plugin-dialog` 2.9.0 and `tauri-plugin-fs` 2.8.0 (2026-12-28, with npm's plugin-dialog 2.9.0 and plugin-updater 2.14.1), `tauri-plugin-process` 2.4.0 (#791, to match npm's minor) | done: each is the newest 2.x on 2026-12-28 | a reviewed `cargo update` (the edge rule in the follow-ups doc); the app lanes | nothing masked: `tauri-utils` 2.10.1 already cleared RUSTSEC-2025-{0075,0080,0081,0098,0100} in T9 (operator ruling 2026-10-12) | RUSTSEC-2024-0370 (`glib-macros`/`gtk3-macros` 0.18) cleared with `tauri` 2.13.1, whose wry left gtk-rs 0.18. #791 cleared the duplicates the `tauri-utils` 2.10.1 move left, except syn 2/3 and synstructure 0.13/0.14, which unify only when the syn-2 ecosystem moves (syn 3 arrives through urlpattern 0.6's icu derives and `cssparser-macros` 0.7). Moving a Tauri crate past npm's minor, or npm past Rust's, stops `tauri build` on any host with npm, while CI's own build passes (`owed/release-readiness/t9/27`), so move both sides together. This refresh's `cargo update` re-rolls the hand-rebound edges (listed in the follow-ups doc); rebind them again |
| `rsa` (via `ssh-key`) | `ssh-key` 0.7.1 and `rsa` 0.10.0 (2026-12-28). The `sqlx` half: 0.9.1 (2026-12-28) took `rsa` out of the `ee/` and `spikes/iroh-mesh` lockfiles | done | the broker's verification path: `ssh-key` 0.7 itself accepts 1024 to 8192 bits, so the broker's own check holds 2048 to 4096 (`future/0106`) | RUSTSEC-2023-0071 and RUSTSEC-2026-0387 (`owed/release-readiness/t9/30`), both masks removed | the broker verifies host-key signatures only; it is on `ed25519-dalek` 3 now, `proxenos-mesh-cert` still on 2 (`owed/release-readiness/t9/142`) |
| `netwatch` (via iroh) | 0.20.3, on `netlink-packet-core` 0.9.0 (2026-12-23) | done: it came with iroh 1.7.0 | none of ours | its half of RUSTSEC-2024-0436 (0.9.0 drops `paste`). The other half went with `libcontainer` (ADR 0039, 2026-12-27) | `iroh` row |

## What done means

Each row is bumped or carries a new written reason, and `deny.toml`'s mask
set and the follow-ups table are re-dispositioned on the bumped tree.
