# owed/release-readiness/t8/05 — Nothing in the repo holds a relay to its clock contract
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** before public launch: A relay that boots with its clock far ahead drops every
> member as expired and does not recover in band; the only defence is a README contract that
> nothing in the repository checks, which is all an outside self-hoster of agora gets, and the
> same outage on a public relay reaches every mesh on it (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — T8.3 (B2), the PR's /review delta
> **Fixed:** PR #1026 (2026-12-22) — shipped crates/proxenos-agora/src/clock.rs::wait_until_synchronised: on Linux agora asks the kernel, before it reads the boot snapshot or binds a port, whether a time service has synchronised the clock, waits for at most 5 minutes with a warning every minute, starts as soon as the clock is synchronised, and else starts anyway with a loud warning (rr-relay-clock-start-1), while a box that refuses the question (a service unit's system-call filter, or ProtectClock=yes) starts at once with a warning; deviation it does not refuse to start, so a relay whose clock is far ahead still starts, after the 5 minutes or at once where the box refuses the question, and drops every member as expired until it is restarted at the right time or gets a boot file with a greater epoch and a SIGHUP, macOS and Windows have no check, a clock that jumps later is not seen, and the clock is not compared with the build's timestamp, which would catch only a clock behind, which heals; pin crates/proxenos-ipc::a_clock_is_synced_below_the_kernels_error_ceiling_only, runs 20261223-033927Z-34261-000000 MET 0/1 and 20261223-033934Z-36541-000000 MET 0/1; pin crates/proxenos-ipc::a_platform_without_the_read_cannot_tell, run 20261223-033937Z-37683-000000 MET 0/1; pin crates/proxenos-ipc::linux_answers_whether_its_clock_is_synced, run 20261223-033828Z-2057208-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_synchronised_clock_starts_agora_at_once, run 20261223-033940Z-39065-000000 MET 0/1; pin crates/proxenos-agora::agora_starts_at_the_probe_that_finds_the_clock_synchronised, run 20261223-033951Z-43197-000000 MET 0/1; pin crates/proxenos-agora::a_clock_that_never_synchronises_starts_agora_at_the_bound_with_a_warning, runs 20261223-033955Z-45156-000000 MET 0/1 and 20261223-033959Z-47350-000000 MET 0/1 and 20261223-034004Z-49614-000000 MET 0/1; pin crates/proxenos-agora::agora_starts_at_once_with_a_warning_when_the_box_cannot_tell, runs 20261223-034008Z-51945-000000 MET 0/1 and 20261223-034014Z-54306-000000 MET 0/1; pin crates/proxenos-agora::a_failed_probe_after_a_no_does_not_end_the_wait, run 20261223-034338Z-41958-000000 MET 0/1; pin crates/proxenos-agora::only_the_childs_own_codes_are_an_answer, runs 20261223-034020Z-57284-000000 MET 0/1 and 20261223-034026Z-60303-000000 MET 0/1; pin crates/proxenos-agora::a_child_that_does_not_end_is_killed_and_cannot_tell, runs 20261223-034031Z-61165-000000 MET 0/1 and 20261223-034136Z-77853-000000 MET 0/1; pin crates/proxenos-agora::the_shipped_binary_checks_the_clock_between_its_config_and_its_boot_snapshot, runs 20261223-034242Z-92083-000000 MET 0/1 and 20261223-034248Z-95323-000000 MET 0/1; pin crates/proxenos-agora::the_shipped_binary_answers_the_clock_probe_by_its_exit_code, runs 20261223-034251Z-97872-000000 MET 0/1 and 20261223-034254Z-137-000000 MET 0/1, and 20261223-033832Z-2060812-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_replaced_binary_still_gets_its_answer_about_the_clock, runs 20261223-033835Z-2061542-000000 MET 0/1 and 20261223-033838Z-2062746-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_reload_during_the_wait_does_not_end_agora_and_a_stop_does, runs 20261223-042106Z-15234-000000 MET 0/1 and 20261223-042111Z-16911-000000 MET 0/1; pin crates/proxenos-agora::a_reload_while_the_boot_snapshot_is_read_does_not_end_agora, runs 20261223-034343Z-45397-000000 MET 0/1 and 20261223-034348Z-48738-000000 MET 0/1; applies when agora starts on Linux
>
> The proof batch had one miss. At f82d066bb001461e89fa5345614eb24606510064 the splice that takes the
> reload listener out of the wait got past its test (run 20261223-034258Z-3541-000000, VIOLATED,
> 1 run, 1 passed). The test sent the reload and the stop back to back, and macOS can report the
> second as the one that ended the process; that cause was shown on a stand-in process, not on the
> test itself. The test was reworked (6babb1bacd15588172eaf2af409b53c22cd4c09a), and its two
> splices, cited above, and its control (run 20261223-042147Z-19303-000000, VIOLATED, 1 run,
> 1 passed) ran at 3c6ee7352a357c49741e88a2130323e145ec580c. The same three had been tried there
> once before, uncited. The other runs above are of the first batch.
>
> Not shown by a run: a relay that serves under a service unit's system-call filter; a real clock
> that becomes synchronised during the wait; that `main` keeps its reload listener until agora has
> ended, and that the run loop then serves a reload sent while the snapshot is read.
>
> Two sentences below were wrong or are out of date. The repository does carry an agora unit,
> `docs/beta/proxenos-agora-beta.service`, a template that orders after `time-sync.target`. And the
> README no longer asks for a wait unit everywhere: it asks for a time service, and for a wait unit,
> with a start limit, only where agora cannot check the clock itself.

`crates/proxenos-agora/README.md` states a box contract: the box clock is
synced before agora starts, meaning its system unit orders after
`time-sync.target` and a wait unit is enabled. It is the relay's only defence
against a boot clock far off: a boot clock far ahead drops every member as
expired, which does not heal (a clock far behind heals since T8 D2(b),
`owed/release-readiness/t8/03`).
The repo carries no agora unit and no check that a deployed relay meets the
contract. `tools/m105a/stand-up.sh` launches agora directly, but it is a
disposable loopback rig, not a deployment.

Bounds: since t8/03 landed (T8 D2(b)), a relay heals a clock that was
behind on its own, for certs minted with `not_before = 0` as Root mints them. A relay whose clock runs far ahead still drops every member
as expired, with no in-band recovery: the contract is its only defence against
that half. The coordinator's order constraint covered the ceiling's
behind-clock lockout; whether it lifts is the coordinator's and the
operator's call. The proxd sibling, the Linux user unit ordering, is
`owed/release-readiness/t8/02`.

Candidate fixes, all in-repo:
- an agora startup assertion: refuse to start, or WARN loudly, while the
  system reports the clock unsynchronized (for example, the
  `NTPSynchronized` property), or while the clock reads earlier than the
  build's own timestamp;
- t8/03 landed (T8 D2(b)); it covers only the behind half.
