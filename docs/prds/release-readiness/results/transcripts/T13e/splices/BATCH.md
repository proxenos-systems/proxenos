# rr-audit-attribution splice batch

Authored by the independent splice verifier, 2026-10-29. The first nine
patches were made against HEAD `3b263c78` (clean tree; nothing staged); each
row below names the head its CURRENT patch was made at where it differs (S6 at
`ba2a7d69`, the pre-amend twin of `7879c629`; A1, A2, H1 and H2 re-authored at
`07e22049`). engine.rs is byte-identical across all of them, so S1–S6 apply at
every head named: edit, `git diff -- <path>
> <patch>`, `git apply -R`. Each was then re-applied, checked with
`git diff -- <path> | cmp -s - <patch>` (ok for all 9), hashed while spliced,
and reversed. No cargo/build/test was run; discrimination is reasoned from the
pins' assertions and still has to be proved by a run.

Unspliced sha256, per file, at the head each line names:
- `crates/proxenos-capabilities/src/engine.rs` = `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670` at `3b263c78` through `07e22049` (unchanged)
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` = `ad54396ef8f9f893bf0265c9fa22cbe3959dd8ed3a848f0bbe48fea90257ee84` at HEAD `07e22049` (#788 round-1 fix). Earlier: `177765cf…` at `5b750ef4`, `a8880675…` at `8319ba75`, `14493a40…` at `3b263c78`/`7879c629`.
- `crates/proxenos-sandbox/src/backend/native_windows_vm.rs` = `3412676995abecd42363bc05f54bf7371d22024cc79faea5cca2ade7830b5e05` at HEAD `07e22049`. Earlier: `c495c274…` at `3b263c78` (mjolnir runs -043742Z / -043808Z / -043820Z).

Suite: `panoptest run discriminate --root "$PWD" --param filter='<filter>'`
(MET with >= 1 selected and >= 1 failed). The patches are warning-free in principle:
dropped calls whose callee would lose its last non-test caller carry
`#[allow(dead_code)]` (the file already uses that idiom), and an unused
binding is renamed `_x`.

## S1 — `revoke` rows unattributed (revoke's hunk of 8ea57b2e reverted)
- patch: `S1-revoke-rows-unattributed.patch`, sha256 `ef6e21eaf25c4803371094bf71fbf9deb99ae104c04142450578b40be813ab42`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `4803372912f0b021d37a636ce7d8ac13a3135176701373a1dc39944d034cfa2b`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_revoke_rows_carry_the_owner_and_the_revoking_session$/)`
- box: mac-dev
- expected red: `a_revoke_rows_carry_the_owner_and_the_revoking_session`: `assert_eq!(row.1, Some(owner), "actor_user is the owner")` (left `None`).

## S2 — session-close rows drop `actor_user` (helper takes `Option<UserId>`, session close passes `None`)
- patch: `S2-session-close-rows-drop-actor-user.patch`, sha256 `c9b80cad6768a616650a8f38e4ff5ce168fcaf53bdebde692cc85de91e78035e`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `278037e1460b617917138c82b26a3434bd9368e6d9b805e02492b656454dbb7a`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_session_close_rows_carry_the_owner_and_the_session$/)`
- box: mac-dev
- expected red: `a_session_close_rows_carry_the_owner_and_the_session`: `assert_eq!(actor_user, Some(user), "{cap}: actor_user is the owner")`. The revoke path still passes `Some(owner)`, so S1's pin stays green.

## S3 — session close stops at the first root's failed rows (append arm back to `?`)
- patch: `S3-session-close-stops-at-first-root-error.patch`, sha256 `7398e34233cdc96716e2111e1d2b42dec000f2850a28e879a64e7d4de99164ff`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `85b73ca3086414d6093e5225f590ee5bc318d8c8189327dddc03f98725f6b608`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_session_close_revokes_every_root_past_a_failed_one$/)`
- box: mac-dev
- expected red: `a_session_close_revokes_every_root_past_a_failed_one`: `"every root is revoked"` (the second root in `list_by_session` order is never marked; this holds whichever order comes back).
- Scope: only the APPEND arm is spliced. The mark arm's `continue` is left as is (`first_err` is still mutated there, so no `unused_mut`). See the doubts below.

## S4 — `append_revoked_rows` stops at the first failed row (`break`)
- patch: `S4-cascade-stops-at-first-failed-row.patch`, sha256 `e81f6d009d5d00721ece11425790a4781175ab42b2348b4a2e60e2effd0102a1`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `01bec5e3c16f43e595d128d105d5cb131745cd1ffb79cec2efa80c8bc11a9782`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_failed_row_does_not_skip_the_rest_of_the_cascade$/)`
- box: mac-dev
- expected red: `a_failed_row_does_not_skip_the_rest_of_the_cascade`: `assert_eq!(rows.len(), 1, "only the failed row is missing")` (left 0).

## S5 — revoke's failed append forgets the bump (`std::mem::forget(_bump)` on the Err exit)
- patch: `S5-failed-append-skips-the-bump.patch`, sha256 `564eed19bdb20528e5eb7d59679340aa30f8e3b147e8442f036750b1f7e40869`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `dea3d2ef1dfc992902dac051fc17f2e4915a55689f98853671c6844e1a15b49d`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_failed_revoked_append_still_moves_the_generation$/)`
- box: mac-dev
- expected red: `a_failed_revoked_append_still_moves_the_generation`: `assert!(observer.has_changed().unwrap(), "the error exit moves it too")`.

## S6 — session close returns at the first failed WALK (the mark arm's `continue` becomes `return Err(e)`)
At HEAD `07e22049` the patch still applies with `cmp` ok, and engine.rs is unchanged. Since then the pin loops over both refusal orders, each run on a fresh store, so S6 is red as long as `list_by_session` orders the same two inserts the same way in both runs (today: rowid order).
Added 2026-10-29 at HEAD `ba2a7d69`, which changes only the integration test file, so engine.rs is byte-identical. S1–S5 were re-applied there: each passed `cmp` and hashed to its recorded spliced sha above.
- patch: `S6-session-close-stops-at-first-failed-walk.patch`, sha256 `3a6b0dc936a9800fd3a209749e2f136d267a704e9132dabe0875a9a4842f4302`
- spliced `crates/proxenos-capabilities/src/engine.rs`: `86910d02eaba838a27e5a6a8b04715e5917153706f1ac87d3be85259132e1da8`
- unspliced: `193313001911a1cad8b3f3553fb94231ece50c5d3353d583840c2dc8a08f8670`
- filter: `test(/(^|::)a_session_close_revokes_every_root_past_a_failed_walk$/)`
- box: mac-dev
- warning-free: `first_err` is still mutated in the append arm, so there is no `unused_mut`.
- expected red: `a_session_close_revokes_every_root_past_a_failed_walk`: `assert!(engine.get(other)…revoked_at.is_some(), "the other root is revoked past the failed walk")`.
- ORDER CAVEAT: the pin goes red ONLY if `list_by_session` returns the refused root FIRST. If the other root came first, it would be revoked and its row written before the refused walk returned, and every assertion would pass under S6. Today the order is the rowid order: the table is a rowid table, and `WHERE bound_to_session = ?` reads `idx_capabilities_session`, where tied keys come back in rowid order, which is insertion order, so the refused root is first. SQLite does not guarantee this order. The pin's discrimination therefore rests on unspecified behaviour, which the pin's own "order-free" design says it should not.

## A1 — AVF `create`'s append back to a bare `?` (pre-fix 4 lines; `#[allow(dead_code)]` on `roll_back_failed_append`, whose only non-test caller is gone)
- re-authored at HEAD `8319ba75`. The old patch applied with no offset and identical hunks, but its `index` line named the old blobs, so `cmp` failed; the patch was regenerated from `git diff`.
- re-authored again at HEAD `5b750ef4`, because the old patch no longer applied (the rollback doc above `#[allow(dead_code)]` was reworded). It is the same two edits.
- re-authored at HEAD `07e22049`. The old patch no longer applied (the rollback doc was extended). Same two edits.
- patch: `A1-avf-create-append-bare-question-mark.patch`, sha256 `e0744083cf59f4e3d6939fea2da1e5d4bf63f111461ccdf1daf8b4f740a9a5a6` (at 5b750ef4 `62f13788…`; at 8319ba75 `fb582b0b…`; at 7879c629 `5dff5aab…`)
- spliced `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`: `a0e711dbeafb2863cbf5e4554cf3ff010b0b9787f49e2d0d9c459a7cc241458e`
- unspliced: `ad54396ef8f9f893bf0265c9fa22cbe3959dd8ed3a848f0bbe48fea90257ee84`
- filter: `test(/(^|::)a_failed_created_append_stops_the_vm_and_releases_its_egress$/)`
- box: mac-dev, live AVF (`PROXENOS_LIVE_AVF_TESTS=1`, `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`, signed lib test binary, under `gate.sh avf`'s lock)
- expected red: `backend::native_macos_vm::tests::a_failed_created_append_stops_the_vm_and_releases_its_egress`. The error-string assert still passes (the message is the same). The red is `row.sandbox.termination_reason == Some(Killed{9})`, "the rollback closes the row on its observed stop" (left `None`). The VM is left running until the test process exits.

## A2 — AVF rollback drops its own forfeit call (since `07e22049` the close calls `forfeit_pending_handshake` itself, after a confirmed stop, so no `#[allow(dead_code)]` is needed)
- re-authored at HEAD `8319ba75`, the same way as A1 (only the `index` line changed).
- re-authored again at HEAD `5b750ef4`, because the old patch applied only at a 2-line offset. It is the same edits.
- re-authored at HEAD `07e22049`: only the rollback's call is removed, and the `#[allow(dead_code)]` is dropped because the close still calls it.
- re-authored at HEAD `3f6277f2` (#796's third-delta fix round; tree `b7dde919`, commit `80699efa` after its trailer amends): the same one-line removal, the old patch applied only at a −30 line offset. Run there through the sibling pin named below, `test(/(^|::)an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor$/)`, live under the mac-dev lock: run `20261102-035453Z-94912-000000`, MET (red: `assert_eq!(rig.pending(id).await, [false; 4])`, left `[true; 4]`) — the sibling's `Re-verified:` on `80699efa`, which extended it with the destroy hint's store and read-back.
- patch: `A2-avf-rollback-drops-the-forfeit.patch`, sha256 `923e85b65f75eeab09d77b24fe4535237e2b8bb0e88df4bc5838f8720bcce834` (at 07e22049 `9d11387c…`; at 5b750ef4 `5d862c1c…`; at 8319ba75 `1be81c68…`; at 7879c629 `e1c641a1…`)
- spliced `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`: `69e89d7e68a67311812d90a49d5cc56df97239c29ca2904c6e99d40e593c2215`
- unspliced: `ad54396ef8f9f893bf0265c9fa22cbe3959dd8ed3a848f0bbe48fea90257ee84`
- filter: `test(/(^|::)the_create_rollback_forfeits_the_handshake_before_its_stop$/)`
- box: mac-dev, live AVF (as A1)
- expected red: `the_create_rollback_forfeits_the_handshake_before_its_stop`: `assert_eq!(*at_stop..., Some([false; 4]), "the stop must run with ... forfeited")`. The seeded maps are present at the stop; `close_vm_with` clears them only after it.
- Sibling: `an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor` ALSO goes red under A2. The stop fails, so nothing clears the seeded maps, and `assert_eq!(rig.pending(id).await, [false; 4])` fails. It is not in the filter. Add `| test(/(^|::)an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor$/)` to observe it.

> H1/H2 re-authored at HEAD `07e22049`. The `3b263c78` rows were proved on mjolnir; the hashes below are the new ones.

## H1 — HCS rollback drops `close_uvm` (the let-else and its WARN removed; `close_uvm` is still used by `destroy`)
- patch: `H1-hcs-rollback-drops-close-uvm.patch`, sha256 `ed4001d9943a573013b780d381990c5c7bd3122f703fc77415325d512c7fb1cb` (at 3b263c78 `919c7ad0…`)
- spliced `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`: `606b8dcca0697b852e2f681e51cadc037586051d05d6cd407c18d7cc32d20b83` (compare case-insensitively with `Get-FileHash`)
- unspliced: `3412676995abecd42363bc05f54bf7371d22024cc79faea5cca2ade7830b5e05`
- filter: `test(/(^|::)a_confirmed_create_rollback_closes_the_row_and_releases_egress$/)`
- box: mjolnir
- expected red: `backend::native_windows_vm::tests::a_confirmed_create_rollback_closes_the_row_and_releases_egress`: `assert_eq!(out.err.to_string(), "backend error: audit append: refused")`. The entry is kept, so the error says "may still be running". The rig waits out its 10 s shutdown timeout first. `an_unconfirmed_..._before_its_shutdown` would also go red (`pending_at_shutdown` is `None`).

## H2 — HCS rollback drops its own forfeit call (since `07e22049` `close_uvm` calls `forfeit_pending_handshake` after a confirmed shutdown; no `#[allow(dead_code)]` is needed)
- patch: `H2-hcs-rollback-drops-the-forfeit.patch`, sha256 `9b85456bd423311c554f145e1653b14737a7baa21487be47030dd746454d5b7c` (at 3b263c78 `30f3bc08…`)
- spliced `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`: `88b3424238d69ea7b37982a79f34a6f5c1bcf7e5968dd62fe7bff13335e1ec50`
- unspliced: `3412676995abecd42363bc05f54bf7371d22024cc79faea5cca2ade7830b5e05`
- filter: `test(/(^|::)an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown$/)`
- box: mjolnir
- expected red: `an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown`: `assert_eq!(out.pending_at_shutdown, Some((false, false)), ...)` (left `Some((true, true))`). The confirmed sibling stays GREEN under H2: `close_uvm` clears both maps after a confirmed stop, and that pin does not assert the state at the shutdown.

## Controls (unspliced head `3b263c78`; read VIOLATED, every selected test passed)
- mac-dev: `test(/(^|::)a_revoke_rows_carry_the_owner_and_the_revoking_session$/) | test(/(^|::)a_session_close_rows_carry_the_owner_and_the_session$/) | test(/(^|::)a_session_close_revokes_every_root_past_a_failed_one$/) | test(/(^|::)a_failed_row_does_not_skip_the_rest_of_the_cascade$/) | test(/(^|::)a_failed_revoked_append_still_moves_the_generation$/) | test(/(^|::)a_session_close_revokes_every_root_past_a_failed_walk$/)` (6 selected; on head `ba2a7d69`)
- mac-dev live AVF: `test(/(^|::)a_failed_created_append_stops_the_vm_and_releases_its_egress$/) | test(/(^|::)the_create_rollback_forfeits_the_handshake_before_its_stop$/)` (2 selected)
- mjolnir: `test(/(^|::)a_confirmed_create_rollback_closes_the_row_and_releases_egress$/) | test(/(^|::)an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown$/)` (2 selected)

## Doubts
1. (Closed by 8319ba75: with `PROXENOS_LIVE_AVF_TESTS` set, an empty image or an unsigned binary now FAILS. Only an UNSET env still skips as a pass; the record does not show env, so the batch script must set it.) AVF control can false-pass. The AVF pins self-skip by RETURNING, so they pass without `PROXENOS_LIVE_AVF_TESTS`, without the image, or without the entitlement (`unsigned(...)`). A skipped control reads VIOLATED with every test passed, the same as a real control. The run must show no `skipping <test>` line on stderr (`--success-output immediate`, or read `panoptest output`). A skipped splice run reads VIOLATED instead, so a skip cannot produce a false MET.
2. S3 covers only the append arm. The mark arm is now pinned by `a_session_close_revokes_every_root_past_a_failed_walk` (ba2a7d69) and spliced by S6. That pin depends on order (see S6's caveat).
3. Each A/H filter names only its target. The sibling reds above are expected and not selected.
