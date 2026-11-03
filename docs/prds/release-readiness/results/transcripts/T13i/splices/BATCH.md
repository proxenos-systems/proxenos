# T13i splice batch — the option-D AVF port (#796), commit 3 at `de760bb5`

Authored by rr-avf-port-s2 (Fable 5.1), 2026-11-01. Every patch was made at HEAD `de760bb5` on a clean tree by
`.claude/splices/run.py make` (edit by text, `git diff -- <path>`, restore, `git status` clean) and run by `run.py run`:
`panoptest run discriminate --root <worktree> --param filter='<filter>'`, `git apply` before, `git apply -R` after,
the tree checked clean around each (results `results-de760bb5.jsonl`, 01:07:09–01:16:50 PDT). MET = the named pin
failed under the splice; the clean-tree CONTROL reads VIOLATED (every pin passes); the probe row is a designed
VIOLATED (the autorelease pool is unpinned, S1's recorded residual). The 42 hermetic patch files are 37 distinct mutations: five files are byte-identical to another row's (#13–15 = #2–4;
#32 = #34; #30 = #35 — the digests below agree), each run a second time because a second pin reads the same mutation
from its own side; the count of rows is the count of (mutation, pin) runs, not of mutations. The LIVE splices (M1, M2 at `de760bb5`; the operator's third, `stophandle-settled-leaks-vm`, at `aa0c82f7` = commit 4, `vm.rs` byte-identical, with a fresh control) were run with
`PROXENOS_LIVE_AVF_TESTS=1` under the mac-dev lock, the sandbox test binaries re-signed after each rebuild, from
text edits restored by `git checkout` (`.claude/logs/s2-live-splices-de760bb5.log`, 01:19:46–01:21:49 PDT; `…-aa0c82f7.log`, 01:30:36–01:31:37 PDT); their
patches here are `diff -u` of the committed file against the edited copy. The superseded batches at `14795dc9`
and `dfc80208` (S1's 35 splices, the same mutations on the earlier pin text) are cited by sha in the PR body.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 1 | CONTROL | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261101-080710Z-23278-000000` | violated |
| 2 | `admit-depth-plus-one` | `crates/proxenos-avf/src/listener.rs` | the channel holds one more than the consumer's depth | `package(proxenos-avf) & test(=pins::admit_table)` | `20261101-080722Z-24489-000000` | met |
| 3 | `admit-refused-fd-leaks` | `crates/proxenos-avf/src/listener.rs` | a refused descriptor is never closed | `package(proxenos-avf) & test(=pins::admit_table)` | `20261101-080731Z-24801-000000` | met |
| 4 | `admit-queued-fd-outlives-listener` | `crates/proxenos-avf/src/listener.rs` | an admitted descriptor outlives the channel | `package(proxenos-avf) & test(=pins::admit_table)` | `20261101-080743Z-25472-000000` | met |
| 5 | `admit-closed-answers-yes` | `crates/proxenos-avf/src/listener.rs` | a closed channel answers the guest YES | `package(proxenos-avf) & test(=pins::admit_table)` | `20261101-080752Z-25900-000000` | met |
| 6 | `warn-every-refusal` | `crates/proxenos-avf/src/listener.rs` | every full-backlog refusal reads as not warned before (WARN every time) | `package(proxenos-avf) & test(=pins::a_refusal_warns_once_per_listener)` | `20261101-080804Z-26389-000000` | met |
| 7 | `warn-once-per-process` | `crates/proxenos-avf/src/listener.rs` | the budget is once per process, not per listener | `package(proxenos-avf) & test(=pins::a_refusal_warns_once_per_listener)` | `20261101-080813Z-26741-000000` | met |
| 8 | `closed-warns-every-time` | `crates/proxenos-avf/src/listener.rs` | every closed connection reads as not warned before | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261101-080823Z-27092-000000` | met |
| 9 | `closed-shares-the-budget` | `crates/proxenos-avf/src/listener.rs` | a closed connection spends the backlog's budget | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261101-080833Z-27544-000000` | met |
| 10 | `dup-failure-spends-the-budget` | `crates/proxenos-avf/src/listener.rs` | a dup failure spends (and is quieted by) the backlog's budget (review finding 2) | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261101-080842Z-27888-000000` | met |
| 11 | `dup-failure-at-debug` | `crates/proxenos-avf/src/listener.rs` | a dup failure selects a level below an operator's view | `package(proxenos-avf) & test(=pins::refusal_level_table)` | `20261101-080853Z-28328-000000` | met |
| 12 | `closed-connection-unguarded` | `crates/proxenos-avf/src/listener.rs` | a -1 descriptor reaches BorrowedFd | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261101-080903Z-28675-000000` | met |
| 13 | `prop-depth-plus-one` | `crates/proxenos-avf/src/listener.rs` | the same patch as #2 (one mutation, byte-identical, the property pin's run) | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261101-080913Z-29015-000000` | met |
| 14 | `prop-refused-fd-leaks` | `crates/proxenos-avf/src/listener.rs` | the same patch as #3 (one mutation, byte-identical, the property pin's run) | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261101-080923Z-29479-000000` | met |
| 15 | `prop-queued-fd-outlives-listener` | `crates/proxenos-avf/src/listener.rs` | the same patch as #4 (one mutation, byte-identical, the property pin's run) | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261101-080936Z-29906-000000` | met |
| 16 | `backlog-zero-accepted` | `crates/proxenos-avf/src/listener.rs` | a zero depth reaches tokio's channel | `package(proxenos-avf) & test(=pins::backlog_depth_table)` | `20261101-080947Z-30351-000000` | met |
| 17 | `backlog-over-limit-accepted` | `crates/proxenos-avf/src/listener.rs` | a depth over the permit limit reaches tokio's channel | `package(proxenos-avf) & test(=pins::backlog_depth_table)` | `20261101-081000Z-30861-000000` | met |
| 18 | `sent-refused-true` | `crates/proxenos-avf/src/error.rs` | a refused stop counts as sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081011Z-31310-000000` | met |
| 19 | `sent-threw-true` | `crates/proxenos-avf/src/error.rs` | a thrown stop counts as sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081022Z-31777-000000` | met |
| 20 | `sent-dispatch-timeout-true` | `crates/proxenos-avf/src/error.rs` | a timeout before the dispatch returned counts as sent (the s1-5 case) | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081033Z-32321-000000` | met |
| 21 | `sent-handler-timeout-false` | `crates/proxenos-avf/src/error.rs` | a timeout on a dispatched stop counts as not sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081044Z-32696-000000` | met |
| 22 | `settle-never` | `crates/proxenos-avf/src/vm.rs` | a guest-won stop race stays an error (destroy reports unconfirmed) | `package(proxenos-avf) & test(=pins::a_failed_stop_settles_only_on_a_stopped_vm)` | `20261101-081056Z-33248-000000` | met |
| 23 | `settle-any-state` | `crates/proxenos-avf/src/vm.rs` | a failed stop on a running VM reads as stopped | `package(proxenos-avf) & test(=pins::a_failed_stop_settles_only_on_a_stopped_vm)` | `20261101-081108Z-33638-000000` | met |
| 24 | `settle-reads-state-on-success` | `crates/proxenos-avf/src/vm.rs` | a clean stop costs a queue round trip | `package(proxenos-avf) & test(=pins::a_failed_stop_settles_only_on_a_stopped_vm)` | `20261101-081121Z-34166-000000` | met |
| 25 | `sent-framework-false` | `crates/proxenos-avf/src/error.rs` | a dispatched stop's framework error counts as not sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081134Z-34607-000000` | met |
| 26 | `sent-lost-false` | `crates/proxenos-avf/src/error.rs` | a dispatched stop whose handler was lost counts as not sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261101-081146Z-35201-000000` | met |
| 27 | `state-unknown-reads-stopped` | `crates/proxenos-avf/src/vm.rs` | an unknown raw state reads as Stopped | `package(proxenos-avf) & test(=pins::state_table)` | `20261101-081158Z-35584-000000` | met |
| 28 | `state-swapped-arm` | `crates/proxenos-avf/src/vm.rs` | Stopping reads as Running | `package(proxenos-avf) & test(=pins::state_table)` | `20261101-081211Z-36116-000000` | met |
| 29 | `label-keeps-nul` | `crates/proxenos-avf/src/vm.rs` | a NUL reaches DispatchQueue::new | `package(proxenos-avf) & test(=pins::a_nul_in_a_label_cannot_panic_the_queue)` | `20261101-081224Z-36547-000000` | met |
| 30 | `console-no-close-on-dealloc` | `crates/proxenos-avf/src/config.rs` | the file handles do not own the guest-facing descriptors (the same patch as #35, byte-identical: one mutation, this pin reads the successful build) | `package(proxenos-avf) & test(=pins::console_ends_close_with_the_configuration)` | `20261101-081237Z-37053-000000` | met |
| 31 | `console-attachment-leaks` | `crates/proxenos-avf/src/config.rs` | the attachment is over-retained (0323's other half: the handles never dealloc) | `package(proxenos-avf) & test(=pins::console_ends_close_with_the_configuration)` | `20261101-081249Z-37504-000000` | met |
| 32 | `console-input-writer-kept` | `crates/proxenos-avf/src/config.rs` | the unused input writer stays open (the same patch as #34, byte-identical: one mutation, this pin reads the successful build) | `package(proxenos-avf) & test(=pins::the_unused_console_input_writer_closes_at_once)` | `20261101-081307Z-38099-000000` | met |
| 33 | `console-host-reader-leaks` | `crates/proxenos-avf/src/config.rs` | a second host reader survives a failed build | `package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor)` | `20261101-081325Z-38726-000000` | met |
| 34 | `build-input-writer-leak-failed-path` | `crates/proxenos-avf/src/config.rs` | a failed build leaves the input writer behind (the same patch as #32; this pin reads the failed build) | `package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor)` | `20261101-081342Z-39249-000000` | met |
| 35 | `build-no-close-on-dealloc-failed-path` | `crates/proxenos-avf/src/config.rs` | a failed build leaves the guest-facing descriptors behind (the same patch as #30; this pin reads the failed build) | `package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor)` | `20261101-081359Z-39824-000000` | met |
| 36 | `probe-sync-on-without-pool` | `crates/proxenos-avf/src/vm.rs` | PROBE: does any pin see the drained pool? MET = pinned; VIOLATED = the pool's claim is unpinned | `package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor)` | `20261101-081417Z-40428-000000` | violated |
| 37 | `accept-tasks-unowned` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | an accept loop is spawned outside its owner, so dropping the ActiveVm leaves it running | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::dropping_the_accept_tasks_aborts_every_loop)` | `20261101-081432Z-40900-000000` | met |
| 38 | `serialreads-no-putback` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | an abandoned read is dropped, so the next tick starts a second blocking read | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::an_abandoned_state_read_is_the_next_reads_answer)` | `20261101-081453Z-41575-000000` | met |
| 39 | `late-upgrade-never-stores` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Ok dispatch never upgrades the sticky stop_sent | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261101-081511Z-42195-000000` | met |
| 40 | `late-upgrade-always-stores` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Err dispatch upgrades stop_sent too | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261101-081533Z-42897-000000` | met |
| 41 | `observed-ignores-late-sent` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a Stopped after a late Ok dispatch is labelled the guest's | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)` | `20261101-081549Z-43440-000000` | met |
| 42 | `start-rollback-before-completion` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a rollback runs before the start completes (R23's ownership half) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_timed_out_start_still_completes_and_rolls_back)` | `20261101-081604Z-43944-000000` | met |
| 43 | `handshake-takes-a-raw-fd` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | the handshake future holds a RawFd, so dropping it unpolled leaks the connection | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::avf_control_handshake_future_owns_its_connection_until_polled)` | `20261101-081628Z-44649-000000` | met |
| 44 | LIVE-CONTROL (live, `PROXENOS_LIVE_AVF_TESTS=1`) | (clean tree) | none | `(package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released)) | (package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::twenty_cycles_leave_no_descriptor_thread_or_crash_report))` | `20261101-082010Z-51229-000000` | violated (2 run, 2 passed) |
| 45 | `stophandle-drop-leaks-vm` (live) | `crates/proxenos-avf/src/vm.rs` | the dropped handle never releases its VM reference (the finding's mutant: the console never EOFs) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released)` | `20261101-082051Z-52496-000000` | met (1 run, 1 failed: `not settled within 10 s`) |
| 46 | `stophandle-settled-takes-early` (live) | `crates/proxenos-avf/src/vm.rs` | the reference is taken before the answer decides, so the clean-Ok path drops the OnQueue off the queue | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::twenty_cycles_leave_no_descriptor_thread_or_crash_report)` | `20261101-082131Z-53636-000000` | violated (1 run, 1 passed, no crash report: the off-queue release is silent — enforced by construction, not by a test; named for the record) |
| 47 | LIVE-CONTROL at `aa0c82f7` (live) | (clean tree) | none | `(package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released)) | (package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::twenty_cycles_leave_no_descriptor_thread_or_crash_report))` | `20261101-083039Z-87533-000000` | violated (2 run, 2 passed) |
| 48 | `stophandle-settled-leaks-vm` (live, at `aa0c82f7`) | `crates/proxenos-avf/src/vm.rs` | the settled path leaks the taken VM reference, so a destroyed VM is never released (the finding's second leak) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::twenty_cycles_leave_no_descriptor_thread_or_crash_report)` | `20261101-083119Z-88584-000000` | met (1 run, 1 failed: `not settled within 10 s` — the leaked reference keeps the VM; the drainer thread never exits) |

## Patch digests (sha256)

- `accept-tasks-unowned.patch` `97c5f95dbbfabd2ad285ac43213a7a22d8ad8b627e5ff65903811ec89800b418`
- `admit-closed-answers-yes.patch` `aabbc6e9fe06f9236893ae9ae0bef64e4b4f59ad2497ea93c8c57a8263eb7761`
- `admit-depth-plus-one.patch` `8790930e7219820286eac18e5327d34d829300952e8e84782acf98dbd02616d0`
- `admit-queued-fd-outlives-listener.patch` `c2b19cca32ac9536772ed2d7d566ca216ed553adcd2378982898a85aafc0ffe1`
- `admit-refused-fd-leaks.patch` `03db8d7c21fab7dfded0f98a0080ac0d6bbbc54ed7521c54e5e110d34d4fdde7`
- `backlog-over-limit-accepted.patch` `f4d9b3fc5faf97900391a1185f28d7c24aaee4fa8edd723d1796ceb89b4a7ab6`
- `backlog-zero-accepted.patch` `2bc21fe9e61fd2383cbe6499c3de78c4503ba9d9331f1d255d662d347989efdc`
- `build-input-writer-leak-failed-path.patch` `4331f83e5900d2ac2aeb73c783feeff03d70a67ee8830c0e30549a8860dd6fef`
- `build-no-close-on-dealloc-failed-path.patch` `dafbf8a0cb63067a6feb91644505faacad515c72bb9d38fc47452ecb914d82f4`
- `closed-connection-unguarded.patch` `48ece0f592a1c4ab7df073dc72566fe4a484f6acd0586510573496aca14e5659`
- `closed-shares-the-budget.patch` `c47e19359c289496a3259dcc4b3ead12261312cf2e9b00e51ebf91c061813f6f`
- `closed-warns-every-time.patch` `9f0efdf3fefc25d82ec52e6cb0347867821b7d63231d187857bb9a694d027079`
- `console-attachment-leaks.patch` `9ce6db844ae39fd875358500084bede855c90accc42c9937fdd5bb69a5f2f31a`
- `console-host-reader-leaks.patch` `106f57ad238c2cd648cbe6451cf9aa644f443560cbed066404b5d8a2ef58e3cc`
- `console-input-writer-kept.patch` `4331f83e5900d2ac2aeb73c783feeff03d70a67ee8830c0e30549a8860dd6fef`
- `console-no-close-on-dealloc.patch` `dafbf8a0cb63067a6feb91644505faacad515c72bb9d38fc47452ecb914d82f4`
- `dup-failure-at-debug.patch` `feb58285a110d9a85627e25b6f1112347632135ebf960e41bdfab1389cebdf15`
- `dup-failure-spends-the-budget.patch` `59c8f5e6a24db96b0f824e78e117430cfb68b30337f8eb308a922fc000e216d1`
- `handshake-takes-a-raw-fd.patch` `e1294dcaab7be739a9dce6cfdb4d7261bea48124e5d00ca214a86106bd72a27a`
- `label-keeps-nul.patch` `d26dbe4ba62a9f7a8c859b1749005681b3477f61976bfc527d95d60d5df1081c`
- `late-upgrade-always-stores.patch` `cfb5f5ca0b3f9ee2d1011bd4032039eda2887123efdad775f5eeb69b09a44a93`
- `late-upgrade-never-stores.patch` `366720a56c71ea4cc63bcdfb6d22dae8ebcf6b90bf3313ba7ae5a5b5caf433f9`
- `observed-ignores-late-sent.patch` `a3c3076a81e6556a4ed57ae940e38d0a882bd94fafaf37096aacda2f909839d1`
- `probe-sync-on-without-pool.patch` `0fc59fb12b6d78b9446fd4bf3b75d250624e56eacbdb8688829ed52a266b4ab7`
- `prop-depth-plus-one.patch` `8790930e7219820286eac18e5327d34d829300952e8e84782acf98dbd02616d0`
- `prop-queued-fd-outlives-listener.patch` `c2b19cca32ac9536772ed2d7d566ca216ed553adcd2378982898a85aafc0ffe1`
- `prop-refused-fd-leaks.patch` `03db8d7c21fab7dfded0f98a0080ac0d6bbbc54ed7521c54e5e110d34d4fdde7`
- `sent-dispatch-timeout-true.patch` `21e77e9e0f3d86e0800770f22c2ab10c72cce1866be511c18d972b8c9edad4d1`
- `sent-framework-false.patch` `f8291e8fd33e98c435a864b9191c648db48cf68f7a37835bd4f5dc229e17b174`
- `sent-handler-timeout-false.patch` `4fe28a8aacbac0c756679864c5c3cee27010bffcf386f69b133a22779f1daf05`
- `sent-lost-false.patch` `ff3cbfe1cf29c4c68a73a67bd58349ad4f20ebd8026fcdd8262cfe9c4899100e`
- `sent-refused-true.patch` `48aaf58b1084037f97ef425ed345a1d92208244b8aab7732c2af24e4bc04840d`
- `sent-threw-true.patch` `d900b741a569ef910caebf3927739d41a91bf9ee0f0744c507148b1100183817`
- `serialreads-no-putback.patch` `63b87e1c37f7df608d5b851999e86b63cd7d55a45a14504f05c360c000c67701`
- `settle-any-state.patch` `0abd813bb04e6740af2b4c87f626ebcdc92733235867353dde19b805e474b0fd`
- `settle-never.patch` `a8608cdd22b288babf5f13869dbec441e57424622afae1cba7ce50a1eb2ca5fa`
- `settle-reads-state-on-success.patch` `37a3b23a7b6a7aba24bab52a0b06540957a81041aceab3098a8c4f4dde5f0cb4`
- `start-rollback-before-completion.patch` `6e71fb65b532ed91715e3ea6413052e9690b613dda1e01123319a0a5c9e2fc38`
- `state-swapped-arm.patch` `9f2b6d01a720a83dfb067e55af605b2f6315d0f20ee25d428da0b7513624fa68`
- `state-unknown-reads-stopped.patch` `86cff8c4ccbbb1cc88674a4379b63d1629e3c03cf4f44372a720a8bc2bb81eb1`
- `stophandle-drop-leaks-vm.patch` `799d651e37e3b8f93a1709af0ecc98988889b6bdc68463e10ebc23a1304153cc`
- `stophandle-settled-leaks-vm.patch` `9d6f55d5d3ce438802f41d8d0f211a43f95a4394176a2f266d2b7bfa3b32d534`
- `stophandle-settled-takes-early.patch` `35f2da5713d995f661e101bc16793d15b6b7dffc38defb81c918a18130051052`
- `warn-every-refusal.patch` `142eeef1311bd741f3c1081b5082dc75cbde6547e9842f144ffb9857feebf8f8`
- `warn-once-per-process.patch` `429f69af1f3c57a6de3a730911fc4139f3fbf3ae2a40aac711bd2148e35f5fae`

## The fix round for #796's third delta (findings 1 and 2), at tree `b7dde919` (commit `80699efa`)

Ten splices over the destroy hint and the three-way stop answer, made by `run.py make` at that tree (then commit
`3f6277f2`, amended twice for its trailers with the tree unchanged — `80699efa` is the same tree) and run by `run.py run`
with a fresh control (`.claude/logs/s2-splices-3f6277f2.log`, 19:49:50–19:53:18 PST 11-01). Which rows hold at which sha: rows 39, 40
and 41 (`late-upgrade-never-stores`, `late-upgrade-always-stores`, `observed-ignores-late-sent`) were proved at
`de760bb5` and their patch files no longer apply at `b7dde919` (the fix changed `late_upgrade`'s flag to the `on_sent`
closure and `observed_reason`'s arity around that line); rows 58, 59 and 60 are the same semantic mutations re-authored at
`b7dde919` (`-on-sent`, `-fix-round`) and proved there — the `de760bb5` files stay as they were, their digests above.
Every other row's patch applies at both. The hermetic pins they fire are named in the filter column; the
live pins of the round (`an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`, extended, and
`a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor`, new) ran 2/2 under the mac-dev lock
19:44:37–19:45:02 PST (`.claude/logs/s2-live-fixround3-pins.log`) on the same file; the extended pin's discrimination is
T13e's live splice A2 re-authored at that head (run `20261102-035453Z-94912-000000`, MET; recorded in T13e's BATCH.md).

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 49 | CONTROL (the fix round) | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261102-034952Z-85686-000000` | violated |
| 50 | `observed-stopped-as-the-attempts-own` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a guard that found the VM stopped is recorded as the attempt's own stop (WallClockExceeded on a guest poweroff) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-035012Z-86708-000000` | met |
| 51 | `refused-stopped-unconfirmed` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | Refused{Stopped} stays an unconfirmed stop (the finding's pre-fix shape) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::classify_stop_error_table)` | `20261102-035028Z-87256-000000` | met |
| 52 | `destroy-arm-removed-table` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a destroy's sent stop is recorded Graceful (the pre-fix shape), the table | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::observed_reason_precedence_table)` | `20261102-035044Z-87748-000000` | met |
| 53 | `destroy-arm-removed-loop` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a destroy's sent stop is recorded Graceful (the pre-fix shape), the production loop | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_destroys_sent_stop_labels_the_vm_it_then_stops_killed)` | `20261102-035101Z-88325-000000` | met |
| 54 | `destroy-over-wall-clock` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint outranks the wall clock's own sent stop | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::observed_reason_precedence_table)` | `20261102-035116Z-88758-000000` | met |
| 55 | `destroy-claims-on-the-observation` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a destroy that finds the guest stopped claims the row (its kill over the real exit) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::record_destroy_stop_table)` | `20261102-035132Z-89228-000000` | met |
| 56 | `destroy-hint-never-stored` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a sent failure leaves no hint | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::record_destroy_stop_table)` | `20261102-035149Z-89729-000000` | met |
| 57 | `destroy-hint-on-every-failure` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a refused or thrown stop leaves the hint too (a guest exit after it reads Killed) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::record_destroy_stop_table)` | `20261102-035206Z-90194-000000` | met |
| 58 | `late-upgrade-never-stores-on-sent` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Ok dispatch never upgrades the sticky stop_sent | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261102-035223Z-90675-000000` | met |
| 59 | `late-upgrade-always-stores-on-sent` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Err dispatch upgrades stop_sent too | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261102-035253Z-91428-000000` | met |
| 60 | `observed-ignores-late-sent-fix-round` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | row 41's mutation at `b7dde919`: the close reads `stop_sent` alone, never `late_sent` | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)` | `20261102-040045Z-14556-000000` | met (its own control `20261102-040023Z-13612-000000` violated; `.claude/logs/s2-splices-80699efa-row41.log`, 20:00:23–20:01:03 PST) |

Digests of the eleven patch files (sha256):

- `observed-stopped-as-the-attempts-own.patch` `b5b499dba7d37202f7f2d2227dea6aa7989a20ffa074689bee9f12d64ef4749e`
- `refused-stopped-unconfirmed.patch` `fde6d328bd87466c18ac968a79a0190b917ec0c6999c03bdf032efd632b451d1`
- `destroy-arm-removed-table.patch` `c683f180f1d76d6119dba3a63835100ace91241d51cff526b8d378450aaa9805`
- `destroy-arm-removed-loop.patch` `c683f180f1d76d6119dba3a63835100ace91241d51cff526b8d378450aaa9805`
- `destroy-over-wall-clock.patch` `f3f1dc12a60a2bc08d34a4625ee9f523f03fd655bb6cd95b81087610fd69c471`
- `destroy-claims-on-the-observation.patch` `f69045b683a3a4eaefaaba004fedb6e51a429298bdd5d5ceb764199571af825f`
- `destroy-hint-never-stored.patch` `362d1dd8222aef2c39e50a0da722203819143364afaf75bd800991d4579adabc`
- `destroy-hint-on-every-failure.patch` `9c1636b471223d906ed488e7739e300d23d7023a99de8d4613b63e4bd1510cb5`
- `late-upgrade-never-stores-on-sent.patch` `f8ae3ec7954c6ad87863ca647293d66b88325d5da9508e1722a03f8e175cf40d`
- `late-upgrade-always-stores-on-sent.patch` `2fa1598accc63f9eaac385e8183605191088be56b417735f5518c21703e91277`
- `observed-ignores-late-sent-fix-round.patch` `338b15336f6d6d4b2bcb6b772db0173123836ee3ddbe908861b42902b91cc269`

## The fourth-delta fix round (#796 run 41386698746), at tree `788a831e` (commit `6b68a9a7`)

Five splices over the fourth delta's fix — the observed stop's trigger (finding 1), the late stores under the cleanup
mutex (finding 2) — made by `run.py make` at that tree and run by `run.py run` with a fresh control
(`.claude/logs/s2-splices-6b68a9a7.log`, 20:40:18–20:42:40 PST 11-01). Rows 62 (`observed-stopped-with-the-prior-state`)
and 63 (`late-store-skips-the-mutex`) are new mutations; rows 64, 65 and 66 are rows 50, 58 and 59's mutations
re-authored over the lines this fix changed (`-trigger`, `-under-gate`).
Which rows hold at which sha, continued: rows 50, 58 and 59 held at `b7dde919` and no longer apply at `788a831e`
(corrected by the fifth delta, finding 1: this section's first text named 49 — the control — and the section above
named 16/17 — the untouched `backlog-*` splices — by mistake; both now name the rows whose patches fail to apply);
rows 64, 65 and 66 are the same semantic mutations proved there; every other row's patch applies at `788a831e` except
the six already superseded (39, 40, 41 at `de760bb5`; 50, 58, 59 at `b7dde919`). The round's two live pins
(`an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`, unedited this round;
`a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor`, rewritten through `destroy`) ran 2/2
under the mac-dev lock 20:34:29–20:35:06 PST (`.claude/logs/s2-live-fixround4-pins-6b68a9a7.log`), four minutes before
the commit, on a working tree whose `native_macos_vm.rs` had sha256
`ab86fe1d722cbf03…` (the full digest is in the fix's message) — the digest
`git show 6b68a9a7:crates/proxenos-sandbox/src/backend/native_macos_vm.rs` hashes to as well, so the run was on the
committed test body (the fifth delta's finding 6 asked for this to be in the record).

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 61 | CONTROL (the fourth-delta fix round) | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261102-044018Z-41631-000000` | violated |
| 62 | `observed-stopped-with-the-prior-state` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the observed case records with the state before this attempt (a Paused VM's stop reads Graceful; the fourth delta's finding 1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-044103Z-43548-000000` | met |
| 63 | `late-store-skips-the-mutex` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late flag store does not wait for the cleanup mutex | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_store_waits_for_the_cleanup_mutex)` | `20261102-044122Z-44073-000000` | met |
| 64 | `observed-stopped-as-the-attempts-own-trigger` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a guard that found the VM stopped is recorded as the attempt's own stop (WallClockExceeded on a guest poweroff) (row 50's mutation re-authored over the arm's `Some(trigger)`) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-044042Z-42848-000000` | met |
| 65 | `late-upgrade-never-stores-under-gate` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Ok dispatch never upgrades the sticky stop_sent (row 58's mutation re-authored over the async `on_sent`) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261102-044142Z-44579-000000` | met |
| 66 | `late-upgrade-always-stores-under-gate` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late Err dispatch upgrades stop_sent too (row 59's mutation re-authored over the async `on_sent`) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_dispatch_sets_late_sent_only_on_ok)` | `20261102-044213Z-45403-000000` | met |

Digests of the five patch files (sha256):

- `observed-stopped-with-the-prior-state.patch` `0adb68712c70855dfc6b07d7112815a7e21abe4b4ef8a3891cdeae54752ba448`
- `late-store-skips-the-mutex.patch` `48a3852f5ebdd30d232eb0aaefc1028c5406f5964784b3d1887277e482f58df9`
- `observed-stopped-as-the-attempts-own-trigger.patch` `e5f33b81ef26b95804782f5f5ff8388333899329d530f36838296768813dfa0a`
- `late-upgrade-never-stores-under-gate.patch` `efe02fe9fbe200f6db06f275f053d4e4cd969c8c91beab28a696b3cbc2c0a17d`
- `late-upgrade-always-stores-under-gate.patch` `fb4275d208f438fa83b4f4c3eb178433b305eda300845dafd618b232a11d890f`

## The fifth-delta round (#796 run 41390636265), at tree `61394b9a` (commit `9db0ecff`)

Two splices, made by `run.py make` at that tree and run by `run.py run` with a fresh control
(`.claude/logs/s2-splices-fixround5.log`, 21:15:57–21:17:06 PST 11-01): row 68 is new — the fifth delta's finding 2
(option B, the destroy hint outranking the Paused reason on the observed arm) against the fourth rig row the operator's
option A ruling added; row 69 is row 63's mutation re-authored over `store_under_gate`'s doc, which this round's
finding 3 rewrote (the FIFO bias), so row 63 held at `788a831e` and no longer applies at `61394b9a`. Every other row's
patch applies at `61394b9a` except the seven superseded (39, 40, 41 at `de760bb5`; 50, 58, 59 at `b7dde919`; 63 at
`788a831e`). No live pin changed in this round.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 67 | CONTROL (the fifth-delta round) | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261102-051557Z-29586-000000` | violated |
| 68 | `destroy-hint-over-paused-on-the-observed-arm` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | on the observed arm a destroy's hint outranks the Paused reason (the fifth delta's finding 2, option B) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-051621Z-30646-000000` | met |
| 69 | `late-store-skips-the-mutex-biased` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | a late flag store does not wait for the cleanup mutex (row 63's mutation re-authored over the helper's doc, which now states the FIFO bias) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_late_store_waits_for_the_cleanup_mutex)` | `20261102-051645Z-31252-000000` | met |

Digests of the two patch files (sha256):

- `destroy-hint-over-paused-on-the-observed-arm.patch` `75931b55e8e03f891a0641d0e48ab0f1d97f960ac089d8030eef1ee322e23d37`
- `late-store-skips-the-mutex-biased.patch` `b209daa9f54c8d1de32fee38aea8492383c0bb11d92fc7cbce66289fb77a50be`

## Item 1: one pure `exit_reason` (#796), at commit `7afbb4eb`

Eighteen splices, made by `run_s3.py make` (the same runner as `run.py`) at that commit on a clean tree and run by
`run_s3.py run` with a fresh control (`.claude/logs/s3-splices-7afbb4eb.log`, 22:39:50–22:48 PST 11-01). The first
seven are wrong rows of the function, read by `exit_reason_table`; `exit-one-row-wrong` is the kickoff's "a wrong row
goes red". The other eleven are the sites that feed it, read over the production loop. Eighteen patch files, eighteen
distinct mutations.

Which rows hold at which sha, continued: item 1 removed `observed_reason` and `Trigger`, so seven more patches no longer
apply at `7afbb4eb`. Each held at its own sha; the same intent is proved at this head by the row named:

- 52 and 53 (`destroy-arm-removed-*`) by 77 (`exit-hint-ignored`) and 87 (`hint-not-read`);
- 54 (`destroy-over-wall-clock`) by 74 (`exit-hint-over-sent`);
- 60 (`observed-ignores-late-sent-fix-round`) by 86 (`late-sent-not-read`);
- 62 (`observed-stopped-with-the-prior-state`) by 78 (`poll-note-removed`): the input it mutated is gone, a Paused
  read being a note and not the attempt's trigger;
- 64 (`observed-stopped-as-the-attempts-own-trigger`) by 82 (`guard-as-answered`);
- 68 (`destroy-hint-over-paused-on-the-observed-arm`) by 71 (`exit-one-row-wrong`).

Every other row's patch applies at `7afbb4eb` except the seven already superseded (39, 40, 41 at `de760bb5`; 50, 58, 59
at `b7dde919`; 63 at `788a831e`).

The T7i and T13i rig rows' claims at this head: `evidence.mjs touched 4b40bfa4 7afbb4eb` reports no record pin's body
changed, and the map of the 27 rig rows onto the function's inputs is in `../exit-reason-table.md`, "Existing test rows
on this table". The generator beside it (`../exit-reason-table-gen.py`) asserts each row against a model of today's arms
and of the ruled chain. `observed_reason_precedence_table`'s ten rows are in that map; `exit_reason_table` replaced it.
No live pin changed in this round.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 70 | CONTROL (item 1) | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261102-063950Z-60238-000000` | violated |
| 71 | `exit-one-row-wrong` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | one wrong row: a Paused VM with only the hint reads Killed { 9 } (head's C3) | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064017Z-63059-000000` | met |
| 72 | `exit-paused-over-error` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the Paused reason outranks the Error state | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064045Z-63861-000000` | met |
| 73 | `exit-sent-over-paused` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a sent stop outranks the Paused reason | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064111Z-64572-000000` | met |
| 74 | `exit-hint-over-sent` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint outranks a sent wall-clock stop | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064137Z-65262-000000` | met |
| 75 | `exit-answered-not-sent` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a handler's answer no longer counts as sent | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064203Z-66003-000000` | met |
| 76 | `exit-sent-ignored` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | an earlier attempt's sent stop no longer counts | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064229Z-66732-000000` | met |
| 77 | `exit-hint-ignored` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint is ignored | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-064256Z-67447-000000` | met |
| 78 | `poll-note-removed` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | no poll read notes Paused (head's C3: Graceful, or Killed { 9 }) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_reread_after_a_polled_pause_closes_the_row_by_the_order)` | `20261102-064323Z-68180-000000` | met |
| 79 | `poll-note-not-while-enforcing` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | an enforcing poll's Paused read is discarded (head's row 5) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_pause_the_enforcing_poll_saw_outranks_the_wall_clock)` | `20261102-064351Z-68904-000000` | met |
| 80 | `poll-note-cleared-on-a-resume` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the note does not stay counted: a Running read clears it | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_pause_the_enforcing_poll_saw_outranks_the_wall_clock)` | `20261102-064418Z-69617-000000` | met |
| 81 | `reread-note-removed` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the re-read under the gate discards a Paused read (head's first-cause rule at a retry) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_pause_seen_at_the_retrys_reread_outranks_the_wall_clock)` | `20261102-064447Z-70324-000000` | met |
| 82 | `guard-as-answered` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the guard's observation counts as this attempt's sent stop (a guest poweroff reads WallClockExceeded) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-064515Z-71027-000000` | met |
| 83 | `answered-as-a-read` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a handler's answer reads as a guest's own stop | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active)` | `20261102-064543Z-71731-000000` | met |
| 84 | `poll-error-as-stopped` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the poll's Error is recorded as a Stopped | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason)` | `20261102-064611Z-72456-000000` | met |
| 85 | `reread-error-as-stopped` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the re-read's Error is recorded as a Stopped | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_reread_after_a_polled_pause_closes_the_row_by_the_order)` | `20261102-064641Z-73198-000000` | met |
| 86 | `late-sent-not-read` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a late dispatch's flag is not read at the close | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)` | `20261102-064709Z-73911-000000` | met |
| 87 | `hint-not-read` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint is not read at the close | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_destroys_sent_stop_labels_the_vm_it_then_stops_killed)` | `20261102-064739Z-74643-000000` | met |
| 88 | `stop-sent-not-kept` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | an attempt's sent stop is forgotten | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason)` | `20261102-064808Z-75373-000000` | met |

Digests of the eighteen patch files (sha256):

- `exit-one-row-wrong.patch` `7784904124fc32258d898c242388872c2593a68a536a3aa1640d4169e638055d`
- `exit-paused-over-error.patch` `2871cf4fe3d183f0ab40563c8f0f43a373b70c6a90af2bf068576f76951e24c2`
- `exit-sent-over-paused.patch` `18d13f4170853f41442939ec9aca4e761c7eb7fba3b66ed6d416a8ff524ddb48`
- `exit-hint-over-sent.patch` `90f36048733393c543df67b962aa92ca17651ae7ba547a18b31512efe695fb9b`
- `exit-answered-not-sent.patch` `948f6cc82dba6d59ba2a52054c5baa7a5fef07e8582cbb7c661e1aa254872c29`
- `exit-sent-ignored.patch` `c4b2fc1cc0a8cd28dcc2158d339ee53b3b175be510035a59f5c764b5feefeb91`
- `exit-hint-ignored.patch` `4e4bca2b421db445e07cc94d77d13410cf563c9ae4dc1d2e934a655c6244e3fe`
- `poll-note-removed.patch` `e1f06d27227999c3f9cac06230eb40c4540af80790e98d7ad857e78fa9f1ab11`
- `poll-note-not-while-enforcing.patch` `657de988b060785fd1c460895c5dc1410c88f0edbe780e1b220dae7e86206e3d`
- `poll-note-cleared-on-a-resume.patch` `e6c617febc10760c6de9de75d7cb6fcbc2a91946252a5bfa15b285639a5a3df9`
- `reread-note-removed.patch` `e286f0179bfb9fff69245bc819523a4889a2c5871589684ef4fd73f9f9248472`
- `guard-as-answered.patch` `629eaefdbd899fc4d01939e9b87226d2d29870601fc38ab222fa5f5ea5b6dc7c`
- `answered-as-a-read.patch` `a139d1d2bd559b01b111d6668110e36c153b8859aed9b204eb09c4d6f55b8507`
- `poll-error-as-stopped.patch` `4baa949d3c8d0e6abcffd28b399a1675f9ee8d07c88c24388dbdac6a50da0fca`
- `reread-error-as-stopped.patch` `b8ff6b746968da7f3b09e519301e5ee83dc59b140aaffc146cd92fc431103b3f`
- `late-sent-not-read.patch` `585491d41798beebfdbabc05aeee1dbef0ece4ff7c2a238aa7b6498459358bc3`
- `hint-not-read.patch` `7742c8b30e70529bb7f2cfd9a7f3fe0c80b4dd3b7aa55bc9a7cf4ecbd2b2dca2`
- `stop-sent-not-kept.patch` `eceeee2a291c135ab741f0c021aa0cef792a84a7448523ef776615765520ec1b`

## Item 1's delta (`/review 7ada010c.. high opus`, run 41403226042), at the fix commit `f082987d`

Ruled rr-avf-port-s3-5. The fix changes no production behaviour: a test's input became an enum, `Exit` gained `Hash`.
Twenty-one splice runs and a fresh control, by `run_s3_fix.py run` at that commit on a clean tree
(`.claude/logs/s3-splices-f082987d.log`, 23:23:34–23:36 PST 11-01). Control VIOLATED, as designed; every splice MET.

**A correction to the section above.** Its sentence that `evidence.mjs touched 4b40bfa4 7afbb4eb` "reports no record
pin's body changed" is true, but says nothing about a pin a record names only in prose, and `results/T7i.jsonl` names
one that way: "the precedence table (5 rows)", "M-S3 sent made non-sticky -> the precedence table red (row 2)". That
table is `a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason`: `[ObservationCase; 5]` at T7i's rev
`c85e460f`, row 2 "the first attempt was sent (sticky)". It is not `observed_reason_precedence_table`, which `80699efa`
added on this branch and `7afbb4eb` removed. Rows 81 and 88 are not T7i's proofs: 88 drops the flag where T7i's
overwrites it, and 81 reads a different pin.

**T7i's macOS splices at this head (rows 90–101),** each on the pin the T7i record names, re-authored where the code
they mutated has moved:

- M-S1, finalize-on-error restored (the `Err` arm closes the row), rows 90–94: one mutation and five byte-identical
  patch files, one per pin (sha256 `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`).
- M-S2, the Paused-while-enforcing arm removed, row 95.
- M-S3, "sent" made non-sticky (`stop_sent = failure.sent`), row 96.
- The review round's pause-at-the-deadline rule, rows 97–101, one patch run five times (T7i's 5 of 5). The expression
  T7i spliced, `|| state_now == VirtualMachineState::Paused`, is gone; its successor is the re-read's
  `Some(VmState::Paused) => paused_seen = true`. T7i's stall residual stands: a runtime stalled past ~200 ms lets the
  poll see the pause first, and the pin then passes without this line. None of these five runs went green.

`results/T7i.jsonl` stays at its rev. The classification first read these splices at `52a2e899` (control
`20261102-070704Z-33607-000000`, the deadline row once; `.claude/logs/s3-t7i-reprove-52a2e899.log`); these rows
are the record.

**Which rows hold at which sha, continued.** Rows 102–108 re-run rows 71–77 and row 109 re-runs row 82, from the
same patch files, because their pins changed: `exit_reason_table`'s duplicate-row key, and the observed-stop test's
input. Row 110 is new: a destroy's hint over the Paused reason in `exit_reason`, on the observed-stop pin, so the
typed hint row is proved to read the hint. Rows 71–77 and 82 held at `7afbb4eb`. Every other row's patch applies at
`f082987d` except the fourteen already named (39, 40, 41, 50, 52, 53, 54, 58, 59, 60, 62, 63, 64, 68). Checked by
script, as are the row numbers above. No live pin changed in this round.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 89 | CONTROL (item 1's delta) | (clean tree) | none | `package(proxenos-avf) | package(proxenos-sandbox)` | `20261102-072334Z-75726-000000` | violated |
| 90 | `t7i-finalize-on-error-1` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the row closes on a failed stop (T7i's M-S1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active)` | `20261102-072408Z-77350-000000` | met |
| 91 | `t7i-finalize-on-error-2` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the row closes on a failed stop (T7i's M-S1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::repeated_avf_wall_clock_attempts_close_the_row_once)` | `20261102-072459Z-78691-000000` | met |
| 92 | `t7i-finalize-on-error-3` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the row closes on a failed stop (T7i's M-S1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason)` | `20261102-072550Z-79868-000000` | met |
| 93 | `t7i-finalize-on-error-4` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the row closes on a failed stop (T7i's M-S1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_destroy_claim_between_avf_attempts_owns_the_row)` | `20261102-072639Z-81002-000000` | met |
| 94 | `t7i-finalize-on-error-5` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the row closes on a failed stop (T7i's M-S1) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason)` | `20261102-072708Z-81734-000000` | met |
| 95 | `t7i-paused-while-enforcing-removed` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a Paused read is terminal while enforcing (T7i's M-S2) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason)` | `20261102-072740Z-82566-000000` | met |
| 96 | `t7i-sent-non-sticky` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a later attempt overwrites an earlier attempt's sent (T7i's M-S3) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason)` | `20261102-072814Z-83371-000000` | met |
| 97 | `t7i-deadline-read-discarded` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the read under the gate at the deadline discards Paused (T7i's review-round splice, its successor line) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_vm_paused_at_the_wall_clock_records_the_paused_reason)` | `20261102-072848Z-84192-000000` | met |
| 98 | `t7i-deadline-read-discarded` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the read under the gate at the deadline discards Paused (T7i's review-round splice, its successor line) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_vm_paused_at_the_wall_clock_records_the_paused_reason)` | `20261102-072922Z-85000-000000` | met |
| 99 | `t7i-deadline-read-discarded` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the read under the gate at the deadline discards Paused (T7i's review-round splice, its successor line) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_vm_paused_at_the_wall_clock_records_the_paused_reason)` | `20261102-072954Z-85799-000000` | met |
| 100 | `t7i-deadline-read-discarded` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the read under the gate at the deadline discards Paused (T7i's review-round splice, its successor line) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_vm_paused_at_the_wall_clock_records_the_paused_reason)` | `20261102-073026Z-86656-000000` | met |
| 101 | `t7i-deadline-read-discarded` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the read under the gate at the deadline discards Paused (T7i's review-round splice, its successor line) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_vm_paused_at_the_wall_clock_records_the_paused_reason)` | `20261102-073058Z-87577-000000` | met |
| 102 | `exit-one-row-wrong` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | one wrong row: a Paused VM with only the hint reads Killed { 9 } (head's C3) | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073131Z-88488-000000` | met |
| 103 | `exit-paused-over-error` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the Paused reason outranks the Error state | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073205Z-89323-000000` | met |
| 104 | `exit-sent-over-paused` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a sent stop outranks the Paused reason | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073239Z-90203-000000` | met |
| 105 | `exit-hint-over-sent` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint outranks a sent wall-clock stop | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073313Z-91042-000000` | met |
| 106 | `exit-answered-not-sent` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a handler's answer no longer counts as sent | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073347Z-91853-000000` | met |
| 107 | `exit-sent-ignored` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | an earlier attempt's sent stop no longer counts | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073422Z-92682-000000` | met |
| 108 | `exit-hint-ignored` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the destroy hint is ignored | `package(proxenos-sandbox) & test(=backend::vm_supervisor_task::tests::exit_reason_table)` | `20261102-073457Z-93534-000000` | met |
| 109 | `guard-as-answered` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | the guard's observation counts as this attempt's sent stop (a guest poweroff reads WallClockExceeded) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-073531Z-94386-000000` | met |
| 110 | `exit-hint-over-paused` | `crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs` | a destroy's hint outranks the Paused reason (the typed hint row's proof; the observed-stop pin) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt)` | `20261102-073607Z-95257-000000` | met |

Digests of the nine new patch files (sha256):

- `t7i-finalize-on-error-1.patch` `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`
- `t7i-finalize-on-error-2.patch` `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`
- `t7i-finalize-on-error-3.patch` `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`
- `t7i-finalize-on-error-4.patch` `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`
- `t7i-finalize-on-error-5.patch` `eca6ed2a2fade456ff56706b6458609a7ef9c99c83d481a91d34dfaafb9bd79e`
- `t7i-paused-while-enforcing-removed.patch` `102d2f9891ac1670a45548a1f94cba75238d3f387fb8c84f5bc8f77a902e7613`
- `t7i-sent-non-sticky.patch` `5b629fcd225e91f3a3d46bb77d261c293525c333ade26ba4a011ed5870c14371`
- `t7i-deadline-read-discarded.patch` `cbfa63199ae9f50f1234f6188b1507ad8521d165148bc73f955e49dadff180e8`
- `exit-hint-over-paused.patch` `ac6c8c1f764716d8e20461b15f145acf8eb41fb26683ba502de296d6f7f1ebaa`

**The exit-reason table's probe.** `../exit-reason-table.md` stays the copy the operator ruled on: its first 20077
bytes still hash to `4178418f460563ed960a2f8cf77e14c5eafdfc920bfb8874e751c5b3647ca139`
(`head -c 20077 ../exit-reason-table.md | shasum -a 256`), and a dated note follows them. The note names the probe,
now committed beside it: `../exit-reason-probe.patch` as run (sha256 `7355aafed371b0ab0abe1cb3b137fce84fc4daa2549f3537d56af1a9f458e451`), and
`../exit-reason-probe.log` (sha256 `f24e5e0d52d045e05eb207ea9fbe972d9b9382625f0c1d4140a85f0f9a00a778`), with its two cargo `Compiling` lines dropped
because they carry a local path. The generator was tidied in `f082987d`; its output is byte-identical.

## BATCH rows 1-21 again, at `f3d7880b`

Ruled rr-avf-port-s3-15. `panoptest.toml`'s `[retention]` keeps the last 100 runs, so rows 1-21's verdicts had left the store. The twenty stored patches ran unchanged, each row here the original row plus 110, with a fresh control, by `.claude/splices/run_s3_rows121.py` at `f3d7880b` (2026-11-02, 12:15:52-13:49:54 PST). `crates/` and the manifests were clean; the tree held the docs of the commit that adds this section. Control VIOLATED, as designed; every splice MET. The batch spanned 94 minutes, with long gaps between runs, against about 4 for rows 1-21 (`08:07:10` to `08:10:56` UTC). `pmset -g log` records the Mac asleep from 12:20 to 13:38 PST, across those gaps; each run's stored verdict stands. The control's nextest summary reads `302 tests run: 302 passed (1 leaky)`: `proxenos-avf pins::a_failed_stop_settles_only_on_a_stopped_vm`, LEAK at 0.213 s. Run alone five times under nextest at the same tree, it passed with no LEAK (0.007-0.013 s). Its body is pure, with no child or handle of its own, so this is not recorded as a residual. Their stored verdicts, and every other cited run's still in the store, are `../evidence/verdicts.jsonl`; the runs already gone are `../evidence/evicted-runs.md`.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 111 | CONTROL | (clean `crates/`) | none | `package(proxenos-avf) \| package(proxenos-sandbox)` | `20261102-201552Z-79096-000000` | violated |
| 112 | `admit-depth-plus-one` | `crates/proxenos-avf/src/listener.rs` | the channel holds one more than the consumer's depth | `package(proxenos-avf) & test(=pins::admit_table)` | `20261102-201607Z-80963-000000` | met |
| 113 | `admit-refused-fd-leaks` | `crates/proxenos-avf/src/listener.rs` | a refused descriptor is never closed | `package(proxenos-avf) & test(=pins::admit_table)` | `20261102-201830Z-85709-000000` | met |
| 114 | `admit-queued-fd-outlives-listener` | `crates/proxenos-avf/src/listener.rs` | an admitted descriptor outlives the channel | `package(proxenos-avf) & test(=pins::admit_table)` | `20261102-201916Z-86744-000000` | met |
| 115 | `admit-closed-answers-yes` | `crates/proxenos-avf/src/listener.rs` | a closed channel answers the guest YES | `package(proxenos-avf) & test(=pins::admit_table)` | `20261102-202003Z-87883-000000` | met |
| 116 | `warn-every-refusal` | `crates/proxenos-avf/src/listener.rs` | every full-backlog refusal reads as not warned before (WARN every time) | `package(proxenos-avf) & test(=pins::a_refusal_warns_once_per_listener)` | `20261102-202214Z-88932-000000` | met |
| 117 | `warn-once-per-process` | `crates/proxenos-avf/src/listener.rs` | the budget is once per process, not per listener | `package(proxenos-avf) & test(=pins::a_refusal_warns_once_per_listener)` | `20261102-204803Z-90494-000000` | met |
| 118 | `closed-warns-every-time` | `crates/proxenos-avf/src/listener.rs` | every closed connection reads as not warned before | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261102-213830Z-91713-000000` | met |
| 119 | `closed-shares-the-budget` | `crates/proxenos-avf/src/listener.rs` | a closed connection spends the backlog's budget | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261102-213909Z-92646-000000` | met |
| 120 | `dup-failure-spends-the-budget` | `crates/proxenos-avf/src/listener.rs` | a dup failure spends (and is quieted by) the backlog's budget (review finding 2) | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261102-213953Z-93704-000000` | met |
| 121 | `dup-failure-at-debug` | `crates/proxenos-avf/src/listener.rs` | a dup failure selects a level below an operator's view | `package(proxenos-avf) & test(=pins::refusal_level_table)` | `20261102-214039Z-95027-000000` | met |
| 122 | `closed-connection-unguarded` | `crates/proxenos-avf/src/listener.rs` | a -1 descriptor reaches BorrowedFd | `package(proxenos-avf) & test(=pins::a_descriptor_failure_is_error_every_time)` | `20261102-214123Z-98634-000000` | met |
| 123 | `prop-depth-plus-one` | `crates/proxenos-avf/src/listener.rs` | the channel holds one more than its depth | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261102-214211Z-245-000000` | met |
| 124 | `prop-refused-fd-leaks` | `crates/proxenos-avf/src/listener.rs` | a refused descriptor is never closed | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261102-214300Z-2967-000000` | met |
| 125 | `prop-queued-fd-outlives-listener` | `crates/proxenos-avf/src/listener.rs` | an admitted descriptor outlives its consumer | `package(proxenos-avf) & test(=pins::admit_matches_a_bounded_queue)` | `20261102-214349Z-4281-000000` | met |
| 126 | `backlog-zero-accepted` | `crates/proxenos-avf/src/listener.rs` | a zero depth reaches tokio's channel | `package(proxenos-avf) & test(=pins::backlog_depth_table)` | `20261102-214437Z-5530-000000` | met |
| 127 | `backlog-over-limit-accepted` | `crates/proxenos-avf/src/listener.rs` | a depth over the permit limit reaches tokio's channel | `package(proxenos-avf) & test(=pins::backlog_depth_table)` | `20261102-214529Z-6779-000000` | met |
| 128 | `sent-refused-true` | `crates/proxenos-avf/src/error.rs` | a refused stop counts as sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261102-214622Z-8004-000000` | met |
| 129 | `sent-threw-true` | `crates/proxenos-avf/src/error.rs` | a thrown stop counts as sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261102-214714Z-9237-000000` | met |
| 130 | `sent-dispatch-timeout-true` | `crates/proxenos-avf/src/error.rs` | a timeout before the dispatch returned counts as sent (the s1-5 case) | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261102-214807Z-10480-000000` | met |
| 131 | `sent-handler-timeout-false` | `crates/proxenos-avf/src/error.rs` | a timeout on a dispatched stop counts as not sent | `package(proxenos-avf) & test(=pins::stop_classification_table)` | `20261102-214900Z-11713-000000` | met |

## BATCH rows 22-23 again, at `63dd0bf4`

Ruled rr-avf-port-s3-18 (1), from the final review's first finding. Rows 22 and 23 had also left the panoptest store, seconds before the snapshot, so they had no `verdicts.jsonl` line. Their two stored patches ran unchanged, with a fresh control, by `.claude/splices/run_s3_rows2223.py` at `63dd0bf4` (2026-11-02, 19:03:26-19:04:53 PST, the Mac kept awake). `crates/` and the manifests were clean, and the tree was clean. Row 133 replays row 22 and row 134 replays row 23. Control VIOLATED (Summary 302 tests run: 302 passed, 0 skipped), as designed; both splices MET (Summary 1 test run: 0 passed, 1 failed, 12 skipped; Summary 1 test run: 0 passed, 1 failed, 12 skipped). Their verdicts are in `../evidence/verdicts.jsonl`.

| # | splice | file | mutation | filter / pin | run id | verdict |
|---|---|---|---|---|---|---|
| 132 | CONTROL | (clean `crates/`) | none | `package(proxenos-avf) \| package(proxenos-sandbox)` | `20261103-030326Z-24706-000000` | violated |
| 133 | `settle-never` | `crates/proxenos-avf/src/vm.rs` | a guest-won stop race stays an error (destroy reports unconfirmed) | `package(proxenos-avf) & test(=pins::a_failed_stop_settles_only_on_a_stopped_vm)` | `20261103-030331Z-25315-000000` | met |
| 134 | `settle-any-state` | `crates/proxenos-avf/src/vm.rs` | a failed stop on a running VM reads as stopped | `package(proxenos-avf) & test(=pins::a_failed_stop_settles_only_on_a_stopped_vm)` | `20261103-030415Z-25918-000000` | met |
