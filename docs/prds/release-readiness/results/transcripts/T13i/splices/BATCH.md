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
