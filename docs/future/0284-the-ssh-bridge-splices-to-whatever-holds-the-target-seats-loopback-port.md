# future/0284 — The SSH bridge splices to whatever holds the target seat's loopback port

> **Status:** Resolved
> **Kind:** hardening
> **Resolved:** release-readiness owed wave (2026-12-24) — on Windows a seat
> connects an admitted SSH stream only to the process of the running service
> named `sshd` (#1061). See "The check, as built" and "Proof". macOS and Linux:
> future/0331.
> **Blocking:** **The first published Windows build, signed or not**
> (rr-windows-gate-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in
> `docs/security-posture.md` until its fix. On Windows proxd connected an
> admitted SSH stream to whatever held the target port.
> **Related:** the gortyn/phase-8 code security review's W7 (the record
> `docs/prds/gortyn/phase-8-code-security-review.md`; operator ruling
> 2026-10-16: a doc fix then, this item for the check);
> [future/0331](0331-on-macos-and-linux-the-ssh-bridge-does-not-ask-who-holds-the-target-seats-ssh-port.md)
> (macOS and Linux, which this check does not cover);
> [future/0147](0147-a-harnesss-own-ssh-options-override-the-injected-client-config.md)
> §"A loopback impostor on the target seat";
> [future/0271](0271-an-unelevated-windows-seat-cannot-read-the-ssh-host-public-keys.md)
> (the host keys' readability, the same seat posture).

## The gap

proxd on a target seat connects an admitted SSH stream to
`127.0.0.1:<target_port>` on its own machine. It did not ask who listens there,
and a counted grant's use was spent before the connect.

On Windows any local user can take `127.0.0.1:22` while sshd is stopped, and
beside a running sshd too, because sshd shares its address (measured on
2026-12-23, on one Windows build with OpenSSH 9.5p2). The dialer's ssh client
checks the host key against the pins and stops before it logs in, but by then
such an impostor had cost one counted use and had seen the client's banner and
key exchange. A harness that loosens its own host-key check reached it. proxd's
own pin checks do not help: they compare the host keys that the target proxd
serves, and those are the real ones.

## The check, as built

On Windows only (`crates/proxenos-daemon/src/ssh_listener.rs`; the rule is in
`docs/architecture/invariants.md`):

- **Whom it trusts:** the process of the running service named `sshd`, under
  whatever account that service runs (rr-ssh-port-owner-1). Not an account: any
  other process of that account would pass, and an unelevated proxd may not read
  another account's process. Only an administrator can create a service.
- **The first look,** before the verdict and so before a use is spent: every
  listener that could take a connection to `127.0.0.1:<port>` must be that
  process's. If not, the dial is refused with `target_service_unverified`
  (rr-ssh-port-owner-2), at every grant posture. Under `on` and `off` a peer
  that no grant covers still reads its own reason.
- **The second look,** after the connect and before any byte: the other end of
  that one connection must be that process's. If not, the connection is dropped
  unused.
- An answer that is missing, late or unreadable is a failure. A seat makes at
  most four looks at once, and a look has ten seconds.

## Its limits

- Between the two looks another program can take the port. It gets an empty
  connection, and the dialer loses one counted use.
- A local account can block mesh SSH to the seat by holding the port.
- A seat with a different SSH server is refused. No setting names another
  service.
- Windows answers questions about the service only to administrators, services
  and accounts with an interactive logon. A proxd without a signed-in user
  refuses every mesh SSH dial, and warns of it at its start
  (rr-ssh-port-owner-5).
- A peer whose uses are spent reads `target_service_unverified` first, and its
  own reason once sshd holds the port again.
- With OpenSSH 9.5p2 the service's own process holds the server's end of each
  connection. If a later version hands connections to another process, the second
  look refuses them.

## Proof (2026-12-24, #1061)

All at `7ebfb9cdf21e0207b08c45acf4434d84420e8a8d`, with the predictions frozen
before the runs. Each splice takes one rule away and fails its tests with the
predicted message (MET). A control runs the same tests without a splice, and all
of them pass (VIOLATED).

**On macOS,** the rule as a plain function over the table, the daemon, the mesh
crate and the dial door. Controls: `20261224-082122Z-63921-000000` (15 passed),
`20261224-082134Z-70817-000000` (1) and `20261224-082142Z-74999-000000` (2).

| Taken away | Tests, all failing | Splice |
|---|---|---|
| Every row of the table counts, not only the first | `the_first_look_table`, `the_first_look_passes_exactly_when_every_row_that_counts_is_sshds` | `20261224-081526Z-73702-000000` |
| The IPv6 table is read too | `the_first_look_table`, `the_first_look_passes_exactly_when_every_row_that_counts_is_sshds` | `20261224-081603Z-83318-000000` |
| A port that nobody holds is refused | `the_first_look_table`, `the_first_look_passes_exactly_when_every_row_that_counts_is_sshds` | `20261224-081620Z-84396-000000` |
| 127.0.0.1 written as an IPv6 address counts | `the_first_look_table` | `20261224-081628Z-85128-000000` |
| The service is asked again after the look | `a_service_that_stopped_or_restarted_during_a_look_refuses` | `20261224-081636Z-86994-000000` |
| Process id 0 is no running service | `a_service_that_stopped_or_restarted_during_a_look_refuses` | `20261224-081644Z-90062-000000` |
| The other end of the connection must be sshd's | `the_second_look_table` | `20261224-081650Z-93391-000000` |
| It must be this connection, not another client's | `the_second_look_table` | `20261224-081658Z-96213-000000` |
| A row that comes a little late is waited for | `a_late_row_is_waited_for_and_any_other_answer_stands_at_once` | `20261224-081706Z-137-000000` |
| The wait for it is one second | `a_late_row_is_waited_for_and_any_other_answer_stands_at_once` | `20261224-081714Z-4529-000000` |
| The refusal comes before a use is spent | `a_stranger_on_the_port_refuses_before_the_use_is_spent` | `20261224-081722Z-8495-000000` |
| A peer without a grant is not told | `an_uncovered_peer_is_not_told_about_the_port` | `20261224-081732Z-14226-000000` |
| The look also runs at `audit` | `an_audit_posture_still_refuses_a_stranger_on_the_port` | `20261224-081743Z-16274-000000` |
| After a failed look no verdict lets a stream in | `a_failed_look_turns_an_allow_into_a_refusal_and_keeps_a_denial` | `20261224-081753Z-16634-000000` |
| The second look decides | `the_connection_is_confirmed_by_whoever_holds_its_other_end` | `20261224-081803Z-17089-000000` |
| The log names the process that was found | `a_stranger_on_the_port_refuses_before_the_use_is_spent` | `20261224-081814Z-17583-000000` |
| The bridge obeys the second look | `an_unconfirmed_destination_gets_no_byte_and_leaves_the_connection_up` | `20261224-081828Z-19170-000000` |
| The second look is given this connection's own address | `an_unconfirmed_destination_gets_no_byte_and_leaves_the_connection_up` | `20261224-081852Z-20617-000000` |
| The dialer reads the sentence | `ssh_dial_error_wire_codes_are_the_pinned_table` | `20261224-081859Z-20887-000000` |
| The agent's relay gate accepts exactly 37 reasons | `the_relay_gate_excludes_exactly_the_reasons_this_door_authors` | `20261224-081904Z-21315-000000` |
| The dial door does not relay a local-only reason | `refused_reason_relay_is_registry_gated` | `20261224-081928Z-22613-000000` |
| "Access denied" is told apart from other failures | `only_access_denied_reads_as_not_allowed` | `20261224-081935Z-23013-000000` |
| A look without an answer keeps its place | `looks_without_an_answer_keep_their_places_and_the_next_dial_is_refused_in_time` | `20261224-081955Z-24606-000000` |
| The ten seconds include the wait for a place | `looks_without_an_answer_keep_their_places_and_the_next_dial_is_refused_in_time` | `20261224-082008Z-25512-000000` |
| Only "access denied" warns at the start | `the_start_warns_only_when_windows_does_not_let_proxd_ask` | `20261224-082032Z-35768-000000` |
| The refusal's row survives a dialer that leaves | `a_cancelled_caller_keeps_the_row_of_a_stranger_on_the_port` | `20261224-082042Z-40136-000000` |
| At `audit` a peer without a name is refused too | `an_audit_posture_still_refuses_a_stranger_on_the_port` | `20261224-082056Z-46163-000000` |
| Elsewhere a peer without a name is not told | `an_uncovered_peer_is_not_told_about_the_port` | `20261224-082111Z-54283-000000` |

**On Windows 11,** without administrator rights, against the real socket table
and the real service manager. Controls: `20261224-082038Z-14320-000000` and
`20261224-082042Z-31388-000000` (2 passed each).

| Taken away | Test, failing | Splice |
|---|---|---|
| The ports of the real table are read in the right byte order | `a_listener_and_both_ends_of_a_connection_are_found_with_their_owner` | `20261224-081704Z-7628-000000` |
| Two processes on one address are both seen | `two_processes_on_one_address_are_both_in_the_table` | `20261224-081758Z-3424-000000` |
| An unknown service is refused | `a_running_service_has_a_process_and_an_unknown_one_is_refused` | `20261224-081801Z-3884-000000` |
| The first look refuses another process | `another_process_on_the_port_is_refused_by_both_looks` | `20261224-082006Z-6808-000000` |
| The second look refuses another process | `another_process_on_the_port_is_refused_by_both_looks` | `20261224-082025Z-25252-000000` |

Also measured there: the row of a new connection was in the table after at most
0.6 ms in ten runs, and the second look waits up to one second for it. A proxd
started over ssh, without a signed-in session, warned at its start and refused
both dials.

**With a real `sshd` service** (OpenSSH 9.5), without administrator rights, from
a signed-in session, one run of the two tests that need it (each exit 0, 1 passed):

- Another program held `127.0.0.1:22` beside the running sshd. The dial was
  refused with `target_service_unverified`, that program got no connection, and
  the grant's one use was not spent.
- With sshd alone on the port, Windows' own ssh client dialed on the same grant.
  The pinned host key matched, and sshd itself turned the login down, as meant: no
  key was offered. The next dial was refused with `budget_exhausted`, because the
  use was spent.
- One look took 0.62 ms at the median and 1.60 ms at most, in 100 looks.
- The script around the two tests ended with STOP after both had passed: it took
  the word "skipping" in a line of proxd's log for a skipped test. So its last
  step was made by hand afterwards, by reading: sshd alone held the port, and the
  firewall rules were the same as before.

## Where it came from

The gortyn/phase-8 code security review, finding W7 (unit U12, verified by
V6, whose working notes, kept outside the tree, hold the splice-target,
spend-order and pin-site links and the `SO_REUSEADDR` source read; the
record's W7 row is their summary). An uncounted grant spends nothing, so
the burned use needs a counted admission grant (V6's correction). The code
predates gortyn/phase-8, and gortyn/8.4 newly exposed it by making a Windows seat a
`serve_ssh` target.
