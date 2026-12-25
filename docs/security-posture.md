# Security posture

This statement names every known security item that is still open, whose worst effect is
something other than denial of service or address disclosure, and that will not be fixed before
the repository goes public. It was made from a sweep of the open trackers (`docs/future/` and
`docs/prds/*/owed/`), the repository's open dependency alerts and its accepted dependency
advisories, brought up to date at `main` `ed2c3463fa1b3f78cb7465dd2d6f78230d214073`. Items whose
worst effect is denial of service or address disclosure are tracked in the same trackers and are
not listed here.

Each row gives the tracker item, what can go wrong (what, never how; no more than the item's own
text says), why it is accepted, and the ruling that accepted it. Every item stays open in its
tracker until it is fixed. To report a new issue, see [`SECURITY.md`](../SECURITY.md).

Where a row says that nothing inside a sandbox can do something, it means a sandbox without a bind
over the daemon's own folders: its state directory, its runtime directory and the folder of its
programs. Create warns about such a bind when it recognises the folder, and does not refuse it. A
program in such a sandbox can do more than the rows say (`future/0125`,
`owed/release-readiness/t7/15`).

## Accepted until the first published Windows build

An item here does not block the source gate (PRD SRC-2). It is fixed before the first published
Windows build ships, signed or not.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `owed/release-readiness/t6/03` | On Windows, a guest can read and change files inside a folder shared with it that its user's own account may not open (measured) | Accepted at the source gate (PRD SRC-2); fixed before the first published Windows build, signed or not. | rr-sweep-picks-1, rr-windows-gate-1, rr-posture-rows-16 |

## Accepted and named

### Someone outside the trust given to them crosses a boundary

Each needs a configuration the product warns about or does not support, or a precondition that
the row states. `owed/release-readiness/t13/44` is a set of questions not yet measured.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0308` | A planted entry in the dead-man state root can be accepted by a later elevated run | It needs the refusing run's own marker write to fail, in a folder that elevated run has just created and secured; that run still refuses and says to remove the entry. | rr-sweep-picks-1 |
| `future/0309` | A write handle another account opened while a trusted file was loose keeps writing after the file is secured; through a link or junction the folder judged is not the one holding the file; and the check of the store's files judges a link itself, not the file behind it (measured with a junction only) | The held handle needs an account that already controlled the bytes while the file was loose; a link inside a custody folder needs write access the folder rule refuses, though an ancestor above that folder is not checked. Both fixes tried were withdrawn as worse. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/54` | On a macOS exFAT mount without ownership the owner-only checks pass on every state-directory file; what another account sees there is unmeasured | No such state folder is known; it is measured first, then refused or warned about. | rr-sweep-picks-1 |
| `future/0179` | Another OS account on the machine can use the operator's backends and hosted spend, audited as the operator | The stated posture is a single-operator machine, and the guide says to turn the listener off on a shared one. | rr-sweep-picks-1 |
| `future/0125` | A container sandbox given a bind over the runtime directory gains the owner's authority | It needs a bind over the runtime directory, which the product warns about when the sandbox is created; a path alias that the lexical warning misses is N12's documented residual. | rr-sweep-picks-1 |
| `future/0127` | Another local uid can stand in for the agent door under an unsafe runtime-dir ancestor | It needs an unsupported placement whose precondition is documented. | rr-sweep-picks-1 |
| `future/0331` | On macOS, and on Linux with an SSH target port of 1024 or more, another local account that holds a target seat's SSH port receives admitted SSH streams and spends a counted use; a harness that loosens its own host-key check reaches it (port 22 on macOS is not measured) | The dialer's ssh client checks the pinned host key and stops before it logs in. On Windows the port's holder is checked. | rr-ssh-port-owner-4 |
| `owed/release-readiness/t7/15` | A same-user process, or a sandbox under a WARNed state-dir bind, that connects in the boot window keeps a VM's monitor API | It needs a connect in a window of milliseconds at VM create, by a process already running as the user or a sandbox under a bind the product warns about; a running VM cannot be reached anew. | rr-sweep-picks-1 |
| `future/0049` | Host-side tools can follow a link a guest planted on a share after a later rename | The residual is stated in ADR 0027; the share server itself follows no link out of its root. | rr-sweep-picks-1 |
| `owed/release-readiness/t7/01` | On the opt-in Linux container tier, creating a sandbox can leave an empty file or directory in the base image that all sandboxes share, so its path name shows to later sandboxes | Only the name shows, never content. Whoever creates the sandbox chooses the path, never code inside one, and the tier is off unless the owner opts in. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t13/44` | Eight questions about the macOS VM layer are unmeasured. A wrong answer to either of two would be a finding: a race on a VM connection's descriptor, or a process the daemon starts inheriting one | No wrong answer is known. Each question is a short live probe, due before the first release. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t9/156` | A standard user who can change the folder that `install-service` or `uninstall-service` is run from, the helper in it or a folder above it, before an administrator runs the command there, can get administrator or SYSTEM rights (read from the code and Windows' documentation, unmeasured). Somebody who changed the `proxd.exe` before `install-daemon-task` looks at it, or who opened it for writing before then and still has it open, has their program run at each logon of the person who ran the command, with that person's rights, even if they can no longer change it by then. A task that was registered before is not looked at until the command runs again. | A program that was swapped before it starts cannot check itself. The README says to make sure that no other user can change the helper, its folder or a folder above it. The command sees who can change a `proxd.exe`, not whether somebody has changed it or still has it open; the README says to keep that file in a folder of your own. | rr-t9-156-plan-2, rr-t9-156-round-1, rr-posture-rows-13, rr-operator-2659-1 |

### Reach through the mesh or a relay

Most rows are a party the mesh trusts or once trusted keeping reach.
`owed/release-readiness/t9/100` needs only a completed handshake; `future/0190` and
`owed/release-readiness/t8/15` need only admission to the relay and a known endpoint id;
`future/0056` is a set of gaps in the ceremony tooling, and `owed/release-readiness/t9/35` is one
more.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0102` | A revoked grant stays usable on a seat until its hand-carried grant-set file lands | Delivery latency of the hand-carried file is the stated design; coordinator carriage of grant sets is a gate on the public release. | rr-sweep-picks-1 |
| `future/0058` | A revoked device can be readmitted to a relay slot whose floor lags, and a holder of the mesh's root public key can tell a warming slot from none; seats holding the newer list refuse the device | Only the relay lags: a seat holding the newer list refuses the revoked device, and a pure revocation heals when any surviving seat reconnects. The slot tell is limited to a relay's warming window. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/48` | After a relay restart a revoked device can be admitted again at the relay until a member of both its old and the current member list reconnects, with no end while none is online; seats that installed the current list refuse it | Seats that installed the current list keep refusing the device, but a seat that has not is served the older list, which names it. The release ships with this as an accepted risk already written for its gate. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/99` | A revoked endpoint can be readmitted by a lagging relay until a current snapshot arrives; seats refuse it | Only the relay lags, and seats refuse the endpoint throughout; ADR 0028's door amendment states the lag. Settled before the public store release: built, or accepted with the limit stated to users. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/89` | Any mesh member can read another seat's audit log on its own grant | In a single-owner mesh the read crosses no owner boundary, though any one compromised member seat has the same reach, and a hosted relay's coordinator is covered by `owed/release-readiness/t13/85`; due before meshes with more than one owner. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/85` | Whoever holds a relay coordinator's capability key and an endpoint the seat admits, as the relay does, could read a tester's audit log | The rule against composing such a mesh is in force; nothing is exposed today. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/83` | Adding a member, the operator's own seats included, puts that member's private keys on the composing machine | Onboarding beyond the operator and the first testers they set up by hand is held until two things have both shipped: the phone's first compose slice, and the join path with its by-hand copy. | rr-sweep-picks-1 |
| `future/0056` | Composer and capability-key custody gaps in the ceremony tooling | The trust model is sound and each remaining failure mode is caught eventually; the parts still open move those catches earlier. The restart window left by the parts already fixed is `owed/release-readiness/t13/48`, listed above. | rr-sweep-picks-1 |
| `future/0190` | A member of one mesh that has learned an endpoint id of another mesh can send that mesh traffic through a relay, which that mesh drops, and can probe its liveness | A residual stated in the relay design; it already exists on hosted paid relays, and a free relay makes it cheaper to attempt. The item, the input to the free relay tier's design, is a gate on the public release. | rr-sweep-picks-1 |
| `owed/release-readiness/t8/15` | A prober admitted to a seat's relay that knows the seat's endpoint id can tell the seat is online and when it leaves | The prober learns that the seat is online and when it leaves, never an address, a connection or data; the invariants state the limit. The candidate fixes, none built, are upstream or a vendored patch. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/100` | A handshaked peer can make an endpoint send probe traffic to addresses it names, and learns the machine's interface addresses | The QUIC library cannot turn either behaviour off at the pinned version; ADR 0028's door amendment states the gap. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/172` | After a person removes a machine on the phone because its keys may have leaked, the other machines of a mesh with no relay, and no coordinator other than that machine, keep trusting the old keys until the new member list is put on each of them | The user guide states the limit and gives the by-hand step. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t13/216` | After a switch to a new mesh root that is rolled back, a machine that was removed shortly before can be accepted by a seat until that seat fetches the newer member list | Only a seat whose member list file was behind when the switch was prepared. The runbook gives the step that puts the newer list back by hand. | rr-posture-rows-17 |
| `owed/release-readiness/t8/19` | Seats and relays still use relay protocol v2, under which a hostile relay could pass a seat's relay sign-in on to another relay | Once a seat holds its mesh's signed member list it dials only the relays that list authorizes, so the hostile relay would have to be one of those. Requiring v3 would lock out older seats and relays. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t9/35` | The request composer does not refuse a member that the installed member list shows as revoked when it is given as an existing one | No installed member list carries a revocation list today, and the runbook has a stop line. Due before the first revocation ceremony run from the phone. | rr-src2-delta-picks-1 |
| Coordinator roles part 1, the part not yet built (`docs/prds/coordinator-roles/README.md`, no tracker id) | A machine whose capability key was removed still passes its own local grant checks | It reaches only that machine: every seat that has the new member list refuses its connections. The rest of the work is due before any outside tester gets a build (PRD DIST-18). | rr-src2-delta-picks-1 |

### Faults, races and closed sessions

Most rows need a store, kernel, host or environment fault. `future/0087`,
`owed/release-readiness/t11/02` and `owed/release-readiness/t7/30` are races,
`owed/release-readiness/t13/18` follows a client that went away,
`owed/release-readiness/t13/10` follows a shutdown that cut short a long request or a client
that had stopped reading, or a destroy that was not confirmed,
`owed/release-readiness/t11/15` and `owed/release-readiness/t13/154` also follow a guest that
stopped or closed its channel, `owed/release-readiness/t11/15` also a stop that macOS refused,
and `owed/release-readiness/t13/13` also covers a tunnel cut on revocation. `future/0175` follows a
daemon crash. `future/0019`, `future/0106`, `future/0214` and
`owed/release-readiness/t7/31` need no fault: each records an ordinary event with a wrong or
missing reason. `owed/release-readiness/t13/183` needs no fault either, and
`owed/release-readiness/t13/184` follows a daemon stop.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0087` | A destroy that loses a race leaves no record that a person asked for it | A destroy races the sandbox's own exit; the sandbox is torn down and the other arm records a terminal event either way. The gap is reopened at the first multi-user seat or the first audit consumer outside the operator's own seats. | rr-sweep-picks-1 |
| `future/0104` | An audit event can be lost with no detectable sequence gap (the loss path `future/0318` names, seen from the audit-evidence design) | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `future/0238` | A destroy whose row write fails leaves an ACTIVE row and no destroyed event | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `future/0318` | A failed best-effort audit append is lost for good | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/15` | A sandbox that ends by itself just as a destroy arrives (macOS VMs and native Linux), or after a destroy whose stop macOS left unanswered and then refused, can be recorded as killed by that destroy | No attacker: the sandbox has to end in the short time before the destroy sees it, or macOS has to leave a stop unanswered for 12 seconds and then refuse it, which no run has shown. In the first case the sandbox is gone. In the second the destroy returned an error, and the sandbox runs on, still listed as active, until it ends or a later stop works. Somebody did ask for the destroy; only the recorded cause is wrong. | rr-posture-rows-5, rr-posture-rows-10 |
| `owed/release-readiness/t13/10` | A shutdown abort leaves a session recorded open and its grants recorded unrevoked, and a user-bound grant it interrupts can stay live for its owner with no record of its issue; a destroy that is not finished when proxd stops, or that proxd on Windows could not confirm, can leave no record that a person asked for it | No attacker: it needs a request still running, or a client that does not read, when a shutdown's 30 s drain ends, a destroy that proxd could not confirm before it stopped, or, on Windows, any destroy that proxd could not confirm, whose caller got an error. The grant gives its owner nothing they could not ask for again. | rr-t13-10-gate-1, rr-posture-rows-10, rr-operator-posture-binds-1 |
| `owed/release-readiness/t13/13` | A cut, shut-down or errored egress tunnel records zero bytes moved | Only the byte counts are missing: the cut, the shutdown and the error are each still audited with the close's time and an unclean-close flag, a cut also has its denial row, and the architecture docs state the gap for the cut. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/18` | An async calibrate keeps using a hosted credential after its session closed, attributed to the closed session | The job gains no authority beyond the pool-management capability it was checked against. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/42` | A rolled-back create leaves a terminal event with no created event | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/193` | A store that does not answer at session close, or fails during it, leaves grants of that session live | It needs the database to fail or stay locked during a session close. A damaged row can do it too, but only to its own family of grants: those linked to it by derivation. The session is sealed first, so nothing new is minted under it, but a grant it already held stays live with its egress, mesh-dial, agent and credential authority, and nothing retries. An ERROR or WARN is the only record, and a damaged row can leave none. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/183` | A credential handle made for one session can be used by another session of the same owner, also after its own session ended if the grant behind it was not revoked, and the record names the wrong session | Only the store's owner can do it, and the owner can make the same handle again; nothing inside a sandbox can. The handle must still be live. | rr-t13-183-184-gate-1 |
| `owed/release-readiness/t13/184` | A connection refused while proxd stops can lose its denied record | The refusal stands: the connection is not opened. It needs a refusal in the last moments of a stop, and a sandbox can cause the refusal but not the stop. The attempt is recorded first, so that record can be all that is left. | rr-t13-183-184-gate-1 |
| `owed/release-readiness/t13/211` | A session can be recorded as closed with no `session.closed` row in the audit log | It needs the database to fail, or proxd to die, between two writes that follow each other. The session's own record keeps the time and the reason of the close, and its capabilities are revoked before it, unless that revoke fails too (`owed/release-readiness/t13/193`). | rr-posture-rows-3, rr-posture-rows-7 |
| `future/0239` | An unaddressable container init can keep running past its wall clock or a destroy | It needs the container's runtime state to be gone and its cgroup not provably the sandbox's; the wall-clock arm then signals nothing, rather than a possibly recycled process, and retries with a WARN, but a destroy records the sandbox orphaned and leaves the init running unwatched. | rr-sweep-picks-1 |
| `future/0249` | An HCS survivor with no handle is recorded killed without a stop, though its VM may still be running | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/06` | On Windows, a VM left by a failed create may stay untracked, running or never started, until the helper restarts, and if the daemon ends before such a VM is confirmed stopped, its harness image is released (read from the code, not reproduced) | No attacker. After a create that fails, the daemon goes on asking the helper to stop the VM, so one is left running only when the daemon ends, or the helper never confirms, before it has stopped. When the create call itself fails for a sandbox without a harness image, nothing asks for a stop, but such a VM was never started. A failed create alone can leave one that was made and never started, and its image can then be released. No exec reaches that VM, and a running one's worker still blocks a second attach by its own exclusive open of the image. | rr-posture-t6-06-1, rr-posture-rows-17 |
| `owed/release-readiness/t11/02` | A PID-wrap race at startup could signal an unrelated process group, and a survivor whose identity cannot be read is orphaned while its VMM may still run | It needs a process id to wrap within a few instructions at daemon start, or an unreadable process entry; the item's trigger is jailer or density work. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/08` | After a double fault a confined container runs unsupervised and destroy reports success | It needs two faults at once (the pidfd open fails and the rollback's stop observes no death); the container stays confined, but its wall clock is not enforced until the next daemon start's reconcile. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/10` | A sandbox reported failed can briefly hold a live channel and may have been sent its credentials | It needs two things: the store write that records the create must fail, and the sandbox's hello must land in the short window before the rollback forfeits it. The sandbox stays confined, has no egress, and no caller holds its id. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/16` | On Linux, after a restart that does not offer the micro-VM tier, the sandboxes of the run before stay listed as active, a destroy reports success without looking, and a VM that was stuck before the restart runs on past its time limit | A VM whose guest is idle ends itself about a second after the daemon does (measured). By the code, one runs on only when two things come together: it was already stuck, which a program in the sandbox can help to cause, for example by not reading its terminal while an attached user keeps sending input, and one of the tier's startup checks fails at the restart, which nothing inside a sandbox can cause. It has no network, shared folder or control channel left, and the next start that offers the tier ends it. | rr-operator-fc-gaps-1, rr-operator-posture-1070-1 |
| `owed/release-readiness/t11/17` | On Linux, a create whose Firecracker process takes a request and never answers does not end, and a daemon that ends in the middle of a create can leave a Firecracker process that nothing tracks (read from the code, not reproduced) | No attacker: it needs a Firecracker process that hangs, which has not been seen, or a daemon that ends during a create. A process left before its guest started runs nothing, but it holds its harness image, so that recipe cannot launch again until the process is ended by hand or the machine restarts. | rr-operator-fc-gaps-1 |
| `owed/release-readiness/t13/41` | Once both of the daemon's standard streams have failed, a guest can trigger a panic inside a system framework callback; unwinding through those non-Rust frames is undefined behaviour, and the daemon aborts at best | It needs both of the daemon's standard streams to have failed first, which is the operator's environment and out of the guest's reach; a daemon run by its service manager has both open. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/154` | A credential's plaintext can stay unzeroized in the daemon's own memory on three exits, among them a guest that closes its channel during a send | Only the daemon itself can reach that memory, the same class as the documented non-zeroizing send window. | rr-src2-list2-picks-1 |
| `future/0312` | A member list file that is there but cannot be read is skipped with no warning and no audit row. The seat keeps its old list, so a removal in the new one takes no effect, and the first sign is the next restart refusing to start | It needs a local fault: file permissions, an I/O error or a lock that never lifts. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t13/06` | A crash or a failed audit append just after a recipe edit is saved loses that edit's audit row, a widened allowed-kinds list included | It needs a crash or a store fault in that window, which the architecture docs state. On a failed append the caller is told that the change was saved and its audit write failed. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t13/40` | If the macOS virtualization framework's queue hangs, the daemon's own stop of a VM can be recorded as the guest's | It needs a hung queue, which no live run has shown. The stop is still recorded, but its cause is wrong, and the record can lack who asked for it. | rr-src2-delta-picks-1, rr-posture-rows-17 |
| `future/0019` | A command in a sandbox that exits with an error, or whose terminal is closed, is recorded as a failure to start | Only the reason is wrong: the row is written, and its detail carries the exit code or the signal. | rr-src2-delta-picks-1 |
| `future/0106` | An SSH server whose RSA host key is smaller than 2048 or larger than 4096 bits has its proof of identity refused, and the audit row says the signature is invalid when it could not be checked | It fails closed; only the reason is wrong. | rr-src2-delta-picks-1 |
| `future/0175` | After a daemon crash, the capabilities bound to the sessions then open stay recorded as unrevoked, and a later session of the same user can derive from one a capability that outlives every session | The old capabilities cannot be used again themselves, except through a credential handle that has not expired (`owed/release-readiness/t13/183`). Deriving from one needs the owner's right to issue capabilities, which can mint the same capability directly, so no authority is gained today. | rr-src2-delta-picks-1 |
| `future/0214` | When the target seat refuses a sandbox's mesh SSH connection, or its host key does not match the pinned one, the dialing seat's audit row cannot be told from a plain connection failure | The connection is still refused, and a log line carries the cause. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t9/171` | On Windows, if the drive or share that holds proxd's state folder drops out while a start checks the files in it, and comes back before the store opens, a file can be used whose owner and access list were not checked (read from the code, not tried) | It needs that fault within one check of a start, and a file that another account can write in a folder that has just passed its own check. | rr-posture-t9-171-1 |
| `owed/release-readiness/t7/28`, `owed/release-readiness/t7/30`, `owed/release-readiness/t7/31`, `owed/release-readiness/t7/32` | On the opt-in Linux container tier: a failed create leaves no `sandbox.create_failed` row, and a program that failed is recorded as a graceful exit; of two creates at the same time, one can start the other's container before the daemon has checked its cgroup; and after a create that failed at its last step, a container can run on without its time limit and with no row that names it (most of it read from the code, not run) | The tier is off unless the owner opts in. Code inside a sandbox can bring about only the wrong reason for its own end; the rest needs a create that fails, or two at the same time. A container that runs on keeps its memory, CPU and task limits. | rr-posture-rows-17 |
| `owed/release-readiness/t9/173` | When a VM create fails, the error text of the VM monitor or of the system goes into the daemon's log, the audit row and the caller's error unread. On Windows and macOS it is not known whether that text can quote the guest's command line, which carries the literal environment values of the sandbox | It needs a create that fails. Firecracker answers with fixed sentences (read from its code), and the two such errors in our own logs quote nothing. Brokered credentials are never on that line. | rr-posture-rows-17 |

### Supply chain and release

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0172` | An advisory against the vendored share-plane crate would go unseen between two releases | The daily advisory scan cannot see that crate, although it reads the lockfile that names it. The crate's dependencies stay in view, and it is checked by hand before each release. | rr-sweep-picks-1, rr-posture-rows-17 |
| `future/0226` | Build code runs where the attesting token can be minted | The risk lands in every attesting build job in CI on `main`. At a release a separate job makes the attestation and builds nothing. The item blocks no gate and is release-engineering work. | rr-sweep-picks-1, rr-posture-rows-11 |
| `owed/release-readiness/t9/05` | Windows binaries are unsigned | The risk lands at a release, which is gated on its own, not at the source gate. The Windows helper has to be signed in every published Windows build, a beta included. | rr-sweep-picks-1, rr-posture-rows-13, rr-posture-rows-17 |
| `owed/release-readiness/t9/155` | The CI jobs that build the attested proxd bundles, and the jobs that feed them, restore caches, so a poisoned cache entry could end up in an attested bundle, which `selfhost update --from latest` installs on a seat | Planting an entry takes code that already ran in a job on `main`, and these bundles are not the release files. | rr-ci-bundle-caches-1 |
| `owed/release-readiness/t13/61` | Whoever can serve the update manifest can withhold updates | The risk lands at a release, not at the source gate. Due before 1.0. | rr-sweep-picks-1, rr-posture-rows-17 |
| `owed/release-readiness/t9/175` | The daily advisory check does not report every crate that the RustSec database marks as unsound in the root and `ee/` lockfiles: one that comes in only through another crate is missed | Three such advisories were hidden on 2026-12-23. The crates that bring in two of them do not use the unsound code, and no use of the third was found. Fixed before 1.0. | rr-posture-rows-15 |
| `owed/release-readiness/t9/176` | The daily advisory check does not read the lockfile of `spikes/iroh-mesh`, from which the tools of the mesh ceremonies are built, so an advisory against a crate that only it holds can go unseen | The tools are not shipped. A one-off check on 2026-12-23 found 13 vulnerability findings in that lockfile; which of them the tools can reach was not checked. The phone shows what it signs, and the coordinator checks the signature of a published snapshot. | rr-posture-rows-15 |

### Stated limits of the design and the approval screen

Most rows are limits the design states. Several have a change planned or proposed; among them,
`future/0131`, `future/0209` and `owed/release-readiness/t13/49` are defects,
`owed/release-readiness/t9/51` and `owed/release-readiness/t10/02` are hardening items, and
`future/0261` recommends a change not yet decided.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0131` | The phone approval screen omits a relay line on a membership change | A display gap on the phone's approval screen, recorded from real ceremonies; the other gaps the item recorded have shipped fixes. | rr-sweep-picks-1 |
| `future/0170` | A touch approves an ssh login, not the commands that follow | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0208` | A touch approves any repository the key can reach | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0261` | Back-to-back approval asks invite a reflex approval: nothing slows a stream of approved asks, and a repeat of the same action reads the same | Not a release gate; the recommended pause between asks waits on a measurement of its length and the operator's words. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/51` | A member key swapped across two ceremonies shows no warning on either screen | To be fixed before the public App Store release; beta meshes are test meshes. | rr-sweep-picks-1 |
| `future/0015` | In the `claude-code-subscription` dev sandbox, a per-launch install runs beside a live subscription token | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0145` | A tool credential an operator types into a sandbox sits in plaintext in its harness folder on the host and outlives the sandbox | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0256` | The same tool-credential custody gap, seen from its proposed fix | A stated limit of the design. | rr-sweep-picks-1 |
| `owed/release-readiness/t4/04` | Owner-authority raw create, or the owner's own link, can read or alter another recipe's harness image, sign-ins included | A stated limit of the design. | rr-sweep-picks-1 |
| byzantion/phase-1 residual (no tracker id) | A mesh device's transport key at rest can be lifted from a backup and impersonate that one device | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0147` | A harness that loosens its own host-key check can reach an impostor on first contact with a host that is not a seat of the mesh, and on a macOS or Linux seat one that holds the seat's SSH port (`future/0331`); the grant is the backstop | A stated limit of the design. | rr-sweep-picks-1, rr-posture-rows-17, rr-operator-posture0147-1 |
| `future/0162` | A destination can learn public keys bound to other destinations | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0166` | A target cannot tell a sandbox's ssh stream from the operator's | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0149` | Install hosts stay reachable while the agent runs | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0007` | Some newer kernel confinement controls are not used: landlock's rules for TCP ports, signals and abstract sockets | Defense in depth: the current ruleset is correct, and the item stays open for the rest. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/01` | The HCS helper runs as LocalSystem, so a helper bug is a machine compromise | A stated limit of the design. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/49` | On AVF and Firecracker, a sandbox's workload can forge the refusal notices the agent reads; text only | Text only: every request is still judged, and the stated guarantee was reworded to say so; the fix is phase-sized. | rr-sweep-picks-1 |
| `future/0041` | The byzantion/1.5 ceremony did not independently authenticate the channel that carried the root public key | Recorded at the byzantion/1.5 close among the decisions that close deliberately did not make; the advice recorded there is an output-only display of the root key, built before any scanned input. | rr-sweep-picks-1 |
| `future/0209` | On the phone's approval screen, a grant card that covers both logins and git signing reads as if signing were limited to the listed hosts; it is not | A display gap: it can mislead the person reading the card, and changes nothing in what is signed. Due at the next change to that screen's code. | rr-src2-delta-picks-1 |
| `owed/release-readiness/t10/02` | When a request file names a key twice, the iOS root app takes the first value, so another reader of the same file can see a different value | The app's screen and its signature agree, and neither of the project's composers can write a repeated key. | rr-src2-delta-picks-1 |

### Ruled not to block the source gate

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0305` | The approval PIN can land in a stored crash core of a prompt program outside the helper's hardening | Ruled not a blocker of the source gate; it stays as filed. | rr-go-public-picks-2 |
| `owed/release-readiness/t9/94` | An unexplained red in the PR review's permission probe on Linux is a possible gap in its deny posture; a call that read past a deny could carry the CI job's own tokens | Ruled not a blocker of the source gate; it stays as filed. Repository CI, not the product. | rr-go-public-picks-2 |
| `future/0325` | A relay voucher issuer key that may have leaked timing information still signs | A gate on the first release, not on the source gate: no release ships until the key is replaced. | rr-go-public-picks-1 |

### Dependency advisories

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| RUSTSEC-2023-0071 (`rsa`; four Dependabot alerts, one per lockfile that holds it) | A timing side channel in RSA private-key operations; the daemon holds no RSA private key | A patched release exists, `rsa` 0.10.0. Taking it needs breaking upgrades: `ssh-key` 0.7 for the daemon and the SSH agent broker's fuzz package, and `sqlx` 0.9 for the three lockfiles (the root, `ee/` and `spikes/iroh-mesh`) that list the crate through `sqlx-mysql`, which none of them builds (`future/0244`). Accepted on 2026-10-12, as the root `deny.toml` and the advisory table in `docs/release-engineering-followups.md` record, and confirmed on 2026-12-19 with the patched release known; the acceptance covers every lockfile that holds the crate. | rr-src2-list2-picks-1, rr-advisory-text-1 |
| RUSTSEC-2026-0459 (the SQLite bundled by `libsqlite3-sys`; `owed/release-readiness/t9/143`) | SQLite can return uninitialized memory when it opens a database and write-ahead file that a less trusted party wrote | The daemon and the entitlement service open only their own databases. An owner who gives a sandbox a writable mount of the state directory lets it write such a pair, and the product warns about that mount. The fix needs Rust 1.94 and `sqlx` 0.9.1 or later. | rr-advisories-dispositions-1 |
| RUSTSEC-2026-0620 (`curve25519-dalek`; `owed/release-readiness/t9/142`) | Wrong results from curve arithmetic on one processor-specific backend | Our programs hold two versions. In 4.1.3 that backend compiles only under a nightly compiler, and Proxenos ships on pinned stable; 5.1.0 has the fix. So no shipped binary holds the faulty code. A CI check refuses the affected 5.x releases in the main and the `ee/` lockfiles. | rr-advisories-dispositions-1, rr-posture-rows-17 |
| RUSTSEC-2026-0387 (`crypto-bigint`; `owed/release-readiness/t9/30`) | Timing variability in arithmetic meant to be constant-time | Every shipped path that handles a secret key is on a fixed release. The one route left, in the SSH agent broker, only verifies public data, and a CI check allows the old curve crates on that route alone. | advlane-3 |

### Named by the follow-ups list

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| N6 (`docs/prds/repo-correctness-hardening.md`, no tracker id) | A governance gap: the session-expiry audit kind is registered but nothing produces it, so no row records a session's expiry | Named as a governance gap; a session-expiry sweep is a feature. | rr-src2-list2-picks-1 |

## Keeping this list current

This statement covers the trackers at `ed2c3463fa1b3f78cb7465dd2d6f78230d214073` (the base). Before
the repository goes public, the sweep runs again at the declared head of that change:

1. List every tracker file added, changed or deleted since the base:

   ```
   git diff --name-status --no-renames ed2c3463fa1b3f78cb7465dd2d6f78230d214073 <head> -- docs/future 'docs/prds/*/owed/*'
   ```

   The pathspec's trailing `/*` matters: without it the owed items do not match.
2. Read whole every added or changed file whose `Status:` at the head is `Open` or `Owed`, and
   class it: denial of service, address disclosure, outside both, or not a security item. A
   change to a listed item is read for a changed worst effect.
3. Read each item listed above at the head: an item whose `Status:` is no longer `Open` or `Owed`
   leaves the list at its next edit; an item whose worst effect changed is read again.
4. Read each item ruled fixed first (`future/0114`, `future/0120`, and
   `owed/release-readiness/t9/103`, `t11/09`, `t13/14` and `t13/92`) and the `cookie`
   advisory's alert at the head: each is closed, or it needs a new pick before the repository
   goes public.
5. Read the repository's open dependency alerts
   (`gh api 'repos/<owner>/<repo>/dependabot/alerts?state=open'`) and class each the same way.
6. Do a full re-read of every not-security row of the sweep's classification, once, at that head.
7. An item outside both classes that has no pick needs one before the repository goes public:
   fixed first, or accepted and named here with its ruling.
