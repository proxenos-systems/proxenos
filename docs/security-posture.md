# Security posture

This statement names every known security item that is still open, whose worst effect is
something other than denial of service or address disclosure, and that will not be fixed before
the repository goes public. It was made from a sweep of the open trackers (`docs/future/` and
`docs/prds/*/owed/`) and the repository's open dependency alerts at `main`
`9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e`. Items whose worst effect is denial of service or
address disclosure are tracked in the same trackers and are not listed here.

Each row gives the tracker item, what can go wrong (what, never how; no more than the item's own
text says), why it is accepted, and the ruling that accepted it. Every item stays open in its
tracker until it is fixed. To report a new issue, see [`SECURITY.md`](../SECURITY.md).

## Accepted until the first signed Windows binary (9)

These Windows items do not block the source gate (PRD SRC-2). Each is fixed before the first
signed Windows binary ships.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0262` | Another local account can take the IPC or agent-door pipe name, receive the owner's agent requests, or become owner of an empty store | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `future/0301` | Any non-SYSTEM principal that reaches an empty store first becomes its owner | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `future/0306` | Another account can read the seat's relay voucher, a bearer credential, when the cached file carries that account's read entry | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `future/0307` | An account that owns a mesh keyfile can grant itself read of the seat's keys (needs an elevated proxd) | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `future/0284` | A local impostor on a Windows target's loopback ssh port, while sshd does not hold it, receives admitted ssh streams and spends a counted use; a harness that loosens its own host-key check reaches it | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/02` | A process running as the daemon's user may reach files only SYSTEM may open, through the LocalSystem helper (unmeasured) | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/03` | A guest may write host folders its user cannot, through a helper share (unmeasured) | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/20` | A standard user can get a path to SYSTEM when the helper is installed from a folder that user can modify | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/111` | The Windows key-file check does not judge the file's owner, so an elevated or SYSTEM daemon can load a key file another account owns; an unelevated one refuses it (read from the code, unmeasured). The same gap as `future/0307` above | Accepted at the source gate (PRD SRC-2); fixed before the first signed Windows binary. | rr-src2-list2-picks-1 |

## Accepted and named

### Someone outside the trust given to them crosses a boundary (9)

Each needs a configuration the product warns about or does not support, or a precondition that
the row states.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0308` | A planted entry in the dead-man state root can be accepted by a later elevated run | It needs the refusing run's own marker write to fail, in a folder that elevated run has just created and secured; that run still refuses and says to remove the entry. | rr-sweep-picks-1 |
| `future/0309` | A write handle another account opened while a trusted file was loose keeps writing after the file is secured, and through a link or junction the folder judged is not the one holding the file | The held handle needs an account that already controlled the bytes while the file was loose; a link inside a custody folder needs write access the folder rule refuses, though an ancestor above that folder is not checked. Both fixes tried were withdrawn as worse. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/54` | On a macOS exFAT mount without ownership the owner-only checks pass on every state-directory file; what another account sees there is unmeasured | No such state folder is known; it is measured first, then refused or warned about. | rr-sweep-picks-1 |
| `future/0179` | Another OS account on the machine can use the operator's backends and hosted spend, audited as the operator | The stated posture is a single-operator machine, and the guide says to turn the listener off on a shared one. | rr-sweep-picks-1 |
| `future/0125` | A container sandbox given a bind over the runtime directory gains the owner's authority | It needs a bind over the runtime directory, which the product warns about when the sandbox is created; a path alias that the lexical warning misses is N12's documented residual. | rr-sweep-picks-1 |
| `future/0127` | Another local uid can stand in for the agent door under an unsafe runtime-dir ancestor | It needs an unsupported placement whose precondition is documented. | rr-sweep-picks-1 |
| `owed/release-readiness/t7/15` | A same-user process, or a sandbox under a WARNed state-dir bind, that connects in the boot window keeps a VM's monitor API | It needs a connect in a window of milliseconds at VM create, by a process already running as the user or a sandbox under a bind the product warns about; a running VM cannot be reached anew. | rr-sweep-picks-1 |
| `future/0049` | Host-side tools can follow a link a guest planted on a share after a later rename | The residual is stated in ADR 0027; the share server itself follows no link out of its root. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/110` | On macOS a mesh key file whose mode and owner pass can still grant another local user read through an extended access entry (unmeasured) | Unmeasured; the run that confirms it comes first, before the first public production release. | rr-src2-list2-picks-1 |

### Reach through the mesh or a relay (13)

Most rows are a party the mesh trusts or once trusted keeping reach.
`owed/release-readiness/t9/100` needs only a completed handshake; `future/0190` and
`owed/release-readiness/t8/15` need only admission to the relay and a known endpoint id;
`future/0056` is a set of gaps in the ceremony tooling.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0102` | A revoked grant stays usable on a seat until its hand-carried grant-set file lands | Delivery latency of the hand-carried file is the stated design; coordinator carriage of grant sets is a gate on the public release. | rr-sweep-picks-1 |
| `future/0058` | A revoked device can be readmitted to a relay slot whose floor lags, and a holder of the mesh's root public key can tell a warming slot from none; seats holding the newer list refuse the device | Only the relay lags: a seat holding the newer list refuses the revoked device, and a pure revocation heals when any surviving seat reconnects. The slot tell is limited to a relay's warming window. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/48` | After a relay restart a revoked device can be admitted again at the relay until a member of both its old and the current member list reconnects, with no end while none is online; seats that installed the current list refuse it | Seats that installed the current list keep refusing the device, but a seat that has not is served the older list, which names it. The release ships with this as an accepted risk already written for its gate. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/99` | A revoked endpoint can be readmitted by a lagging relay until a current snapshot arrives; seats refuse it | Only the relay lags, and seats refuse the endpoint throughout; ADR 0028's door amendment states the lag. Settled before the public store release: built, or accepted with the limit stated to users. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/105` | A member cert that expires after install may stay a relay member until the next install (unverified) | A reading of the relay's membership that no test or run has checked; the item's next step is the test that confirms it. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/89` | Any mesh member can read another seat's audit log on its own grant | In a single-owner mesh the read crosses no owner boundary, though any one compromised member seat has the same reach, and a hosted relay's coordinator is covered by `owed/release-readiness/t13/85`; due before meshes with more than one owner. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/85` | Whoever holds a relay coordinator's capability key and an endpoint the seat admits, as the relay does, could read a tester's audit log | The rule against composing such a mesh is in force; nothing is exposed today. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/83` | Adding a member, the operator's own seats included, puts that member's private keys on the composing machine | Onboarding beyond the operator and the first testers they set up by hand is held until two things have both shipped: the phone's first compose slice, and the join path with its by-hand copy. | rr-sweep-picks-1 |
| `future/0056` | Composer and capability-key custody gaps in the ceremony tooling | The trust model is sound and each remaining failure mode is caught eventually; the parts still open move those catches earlier. The restart window left by the parts already fixed is `owed/release-readiness/t13/48`, listed above. | rr-sweep-picks-1 |
| `future/0190` | A member of one mesh that has learned an endpoint id of another mesh can send that mesh traffic through a relay, which that mesh drops, and can probe its liveness | A residual stated in the relay design; it already exists on hosted paid relays, and a free relay makes it cheaper to attempt. The item, the input to the free relay tier's design, is a gate on the public release. | rr-sweep-picks-1 |
| `owed/release-readiness/t8/15` | A prober admitted to a seat's relay that knows the seat's endpoint id can tell the seat is online and when it leaves | The prober learns that the seat is online and when it leaves, never an address, a connection or data; the invariants state the limit. The candidate fixes, none built, are upstream or a vendored patch. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/100` | A handshaked peer can make an endpoint send probe traffic to addresses it names, and learns the machine's interface addresses | The QUIC library cannot turn either behaviour off at the pinned version; ADR 0028's door amendment states the gap. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/111` | A mesh member whose certificate lapsed stays admitted at a relay and a shared coordinator until the next member-list install; it keeps receiving member lists and can read the relay's directory | Only the relay and the coordinator lag; every seat refuses the lapsed member. Fixed before the first public production release. | rr-src2-list2-picks-1 |

### Faults, races and closed sessions (19)

Most rows need a store, kernel, host or environment fault. `future/0087`,
`owed/release-readiness/t13/19` and `owed/release-readiness/t11/02` are races,
`owed/release-readiness/t13/18` follows a client that went away,
`owed/release-readiness/t13/10` follows a shutdown that cut a long request short,
`owed/release-readiness/t11/06` and `owed/release-readiness/t13/154` also follow a guest that
stopped or closed its channel, and `owed/release-readiness/t13/13` also covers a tunnel cut on
revocation.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0087` | A destroy that loses a race leaves no record that a person asked for it | A destroy races the sandbox's own exit; the sandbox is torn down and the other arm records a terminal event either way. The gap is reopened at the first multi-user seat or the first audit consumer outside the operator's own seats. | rr-sweep-picks-1 |
| `future/0104` | An audit event can be lost with no detectable sequence gap (the loss path `future/0318` names, seen from the audit-evidence design) | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `future/0238` | A destroy whose row write fails leaves an ACTIVE row and no destroyed event | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `future/0318` | A failed best-effort audit append is lost for good | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/06` | A late-confirmed destroy is recorded as an unexpected termination, losing its capability and reason | No attacker: it needs a stop that lands after its bound, or a guest that stops as its destroy runs; the log keeps the owner, and only the destroy's capability id and reason are lost. A gate on the public release. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/10` | A shutdown abort leaves a session recorded open and its grants recorded unrevoked; no authority reachable | No attacker: it needs a request still running when a shutdown's 30 s drain ends; only the record is wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/13` | A cut, shut-down or errored egress tunnel records zero bytes moved | Only the byte counts are missing: the cut, the shutdown and the error are each still audited with the close's time and an unclean-close flag, a cut also has its denial row, and the architecture docs state the gap for the cut. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/18` | An async calibrate keeps using a hosted credential after its session closed, attributed to the closed session | The job gains no authority beyond the pool-management capability it was checked against. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/19` | A handle row can be minted after its capability was revoked; the handle is unusable | The handle is unusable, since each use re-checks its revoked capability; only the record is wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/42` | A rolled-back create leaves a terminal event with no created event | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/15` | A store fault at session close leaves that session's grants live | It needs the snapshot read to fail during a session close. The session is sealed first, so nothing new is minted under it, but the grants it already held stay live with their egress, mesh-dial, agent and credential authority, and nothing retries; a WARN is the only record. | rr-sweep-picks-1 |
| `future/0239` | An unaddressable container init can keep running past its wall clock or a destroy | It needs the container's runtime state to be gone and its cgroup not provably the sandbox's; the wall-clock arm then signals nothing, rather than a possibly recycled process, and retries with a WARN, but a destroy records the sandbox orphaned and leaves the init running unwatched. | rr-sweep-picks-1 |
| `future/0249` | An HCS survivor with no handle is recorded killed without a stop, though its VM may still be running | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/04` | When both HCS stop calls fail on a running VM it is reported stopped, and its harness image's lock and access entry are released; the VM's own open still blocks a second attach (not observed) | No attacker: under a store, kernel or host fault, the record or a lifecycle observation is incomplete or wrong. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/02` | A PID-wrap race at startup could signal an unrelated process group, and a survivor whose identity cannot be read is orphaned while its VMM may still run | It needs a process id to wrap within a few instructions at daemon start, or an unreadable process entry; the item's trigger is jailer or density work. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/08` | After a double fault a confined container runs unsupervised and destroy reports success | It needs two faults at once (the pidfd open fails and the rollback's stop observes no death); the container stays confined, but its wall clock is not enforced until the next daemon start's reconcile. | rr-sweep-picks-1 |
| `owed/release-readiness/t11/10` | A sandbox reported failed can briefly hold a live channel and may have been sent its credentials | It needs two things: the store write that records the create must fail, and the sandbox's hello must land in the short window before the rollback forfeits it. The sandbox stays confined, has no egress, and no caller holds its id. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/41` | Once both of the daemon's standard streams have failed, a guest can trigger a panic inside a system framework callback; unwinding through those non-Rust frames is undefined behaviour, and the daemon aborts at best | It needs both of the daemon's standard streams to have failed first, which is the operator's environment and out of the guest's reach; a daemon run by its service manager has both open. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/154` | A credential's plaintext can stay unzeroized in the daemon's own memory on three exits, among them a guest that closes its channel during a send | Only the daemon itself can reach that memory, the same class as the documented non-zeroizing send window. | rr-src2-list2-picks-1 |

### Supply chain and release (8)

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0172` | An advisory against the vendored share-plane crate would go unseen | Only the vendored crates themselves are outside the advisory scan; their dependencies stay in view. | rr-sweep-picks-1 |
| `future/0184` | Unpinned inputs to the Windows guest kernel build could ship a tampered kernel in an attested bundle | The risk lands at any Windows bundle build, the attested bundles CI builds from `main` included; the item is due at the next Windows guest kernel change, or before the first tagged release that ships a Windows bundle. | rr-sweep-picks-1 |
| `future/0226` | Build code runs where the attesting token can be minted | The risk lands in every attesting build job, in CI on `main` and at a release alike; the item blocks no gate and is release-engineering work. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/05` | Windows binaries are unsigned | The risk lands at a release, which is gated on its own, not at the source gate. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/18` | Package code in a main-ref job could poison caches the signing jobs restore | The risk lands at a release, which is gated on its own, not at the source gate. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/36` | Release and CI builds trust a download host for the bundler | The risk lands at release and CI builds; the item does not block Gate BETA (a default the operator may change). | rr-sweep-picks-1 |
| `owed/release-readiness/t13/61` | Whoever can serve the update manifest can withhold updates | The risk lands at a release, which is gated on its own, not at the source gate. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/121` | The AppImage build fetches its packaging tools unpinned, so a substituted upstream file could ship in a release AppImage | The risk lands at a release; it blocks the next release build. | rr-src2-list2-picks-1 |

### Stated limits of the design and the approval screen (19)

Most rows are limits the design states. Several have a change planned or proposed; among them,
`future/0131` and `owed/release-readiness/t13/49` are defects, `owed/release-readiness/t9/51` is
a hardening item, and `future/0261` recommends a change not yet decided.
`owed/release-readiness/t9/41` is accepted with `future/0131`.

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0131` | The phone approval screen omits a relay line on a membership change and can truncate a petname | Display gaps on the phone's approval screen, recorded from real ceremonies; the other gaps the item recorded have shipped fixes. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/41` | The tail of a new member's proposed petname can be out of view on the approval screen | The petname is a local name, never signed; the member is identified on the same row by values the screen shows whole. Accepted with `future/0131`. | rr-src2-list2-picks-1 |
| `future/0170` | A touch approves an ssh login, not the commands that follow | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0208` | A touch approves any repository the key can reach | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0261` | Back-to-back approval asks invite a reflex approval: nothing slows a stream of approved asks, and a repeat of the same action reads the same | Not a release gate; the recommended pause between asks waits on a measurement of its length and the operator's words. | rr-sweep-picks-1 |
| `owed/release-readiness/t9/51` | A member key swapped across two ceremonies shows no warning on either screen | To be fixed before the public App Store release; beta meshes are test meshes. | rr-sweep-picks-1 |
| `future/0015` | In the `claude-code-subscription` dev sandbox, a per-launch install runs beside a live subscription token | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0145` | A tool credential an operator types into a sandbox sits in plaintext in its harness folder on the host and outlives the sandbox | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0256` | The same tool-credential custody gap, seen from its proposed fix | A stated limit of the design. | rr-sweep-picks-1 |
| `owed/release-readiness/t4/04` | Owner-authority raw create, or the owner's own link, can read or alter another recipe's harness image, sign-ins included | A stated limit of the design. | rr-sweep-picks-1 |
| byzantion/phase-1 residual (no tracker id) | A mesh device's transport key at rest can be lifted from a backup and impersonate that one device | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0147` | A harness that loosens its own host-key check can reach an impostor on first contact; the grant is the backstop | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0162` | A destination can learn public keys bound to other destinations | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0166` | A target cannot tell a sandbox's ssh stream from the operator's | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0149` | Install hosts stay reachable while the agent runs | A stated limit of the design. | rr-sweep-picks-1 |
| `future/0007` | Newer kernel confinement controls are not used | Defense in depth: the current ruleset is correct, and the item adds newer controls with the next guest-kernel bump. | rr-sweep-picks-1 |
| `owed/release-readiness/t6/01` | The HCS helper runs as LocalSystem, so a helper bug is a machine compromise | A stated limit of the design. | rr-sweep-picks-1 |
| `owed/release-readiness/t13/49` | On AVF and Firecracker, a sandbox's workload can forge the refusal notices the agent reads; text only | Text only: every request is still judged, and the stated guarantee was reworded to say so; the fix is phase-sized. | rr-sweep-picks-1 |
| `future/0041` | The byzantion/1.5 ceremony did not independently authenticate the channel that carried the root public key | Recorded at the byzantion/1.5 close among the decisions that close deliberately did not make; the advice recorded there is an output-only display of the root key, built before any scanned input. | rr-sweep-picks-1 |

### Ruled not to block the source gate (3)

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| `future/0305` | The approval PIN can land in a stored crash core of a prompt program outside the helper's hardening | Ruled not a blocker of the source gate; it stays as filed. | rr-go-public-picks-2 |
| `owed/release-readiness/t9/94` | An unexplained red in the PR review's permission probe on Linux is a possible gap in its deny posture; a call that read past a deny could carry the CI job's own tokens | Ruled not a blocker of the source gate; it stays as filed. Repository CI, not the product. | rr-go-public-picks-2 |
| `future/0325` | A relay voucher issuer key that may have leaked timing information still signs | A gate on the first release, not on the source gate: no release ships until the key is replaced. | rr-go-public-picks-1 |

### Dependency advisories (1)

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| RUSTSEC-2023-0071 (`rsa`; four Dependabot alerts, one per lockfile that holds it) | A timing side channel in RSA private-key operations; the daemon holds no RSA private key | No patched release exists. Accepted on 2026-10-12, as the root `deny.toml` and the advisory table in `docs/release-engineering-followups.md` record; the acceptance covers every lockfile that holds the crate. | rr-src2-list2-picks-1 |

### Named by the follow-ups list (1)

| Item | What | Why accepted | Ruling |
|---|---|---|---|
| N6 (`docs/prds/repo-correctness-hardening.md`, no tracker id) | A governance gap: the session-expiry audit kind is registered but nothing produces it, so no row records a session's expiry | Named as a governance gap; a session-expiry sweep is a feature. | rr-src2-list2-picks-1 |

## Keeping this list current

This statement covers the trackers at `9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e` (the base). Before
the repository goes public, the sweep runs again at the declared head of that change:

1. List every tracker file added, changed or deleted since the base:

   ```
   git diff --name-status --no-renames 9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e <head> -- docs/future 'docs/prds/*/owed/*'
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
