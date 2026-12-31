# owed/release-readiness/t13/85 — no outside tester's mesh is composed while a company machine can hold its coordinator's capability key

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** **Gate BETA, outside distribution** (operator rulings rr-compose-path-3, 2026-11-12,
> and rr-operator-coord-keyless-1, 2026-12-25; the line itself rr-compose-path-4): no outside
> tester's mesh is composed, hand-held first testers included, unless the relay's coordinator is a
> member with no capability key from the mesh's first member list on. Internal testing is not
> gated; does not gate W3.
> **Filed:** 2026-11-15 — proxenos-cf, from the operator's ruling rr-compose-path-3 of 2026-11-12
> (its last clause confirmed the same day) on a finding of the phone-compose design session; number
> assigned by proxenos-cf

## The rule

No outside tester's mesh is composed, hand-held first testers included, unless the relay's
coordinator is a member with no capability key from the mesh's first member list on.

*Until 2026-12-25 the condition was that the coordinator's capability key is made and destroyed on
the tester's own machine and never reaches a company machine (rr-compose-path-3). The operator
replaced it (rr-operator-coord-keyless-1).*

## The gap

- **A mesh on a Proxenos relay names the relay's coordinator as an ordinary member**
  (`docs/prds/byzantion/phase-10-billing-and-subscription.md:1382-1385`;
  `owed/release-readiness/t13/83`). That text treats the membership as transport admission only.
- **A member that holds a capability key can sign its own request envelope.** A serving seat checks
  that the issuer is a member and that the grant wrapped in the envelope covers the operation
  (`crates/proxenos-daemon/src/stoa.rs:149-173`; clause 5, `crates/proxenos-kernel/src/stoa.rs:13-19`).
  The operations this reaches include a seat's audit-log read, its pool read, and local inference on
  a seat that serves it. So the coordinator is "transport admission only" exactly when nobody holds a
  capability secret for it. Read from the code, and RUN on mac-dev against a real proxd by the
  phone-compose host spike (its spike branch at commit `8c40dc00`,
  `spikes/phone-compose/tests/loopback.rs`; dialled on loopback, the throwaway seat bound all
  interfaces, gated only by admission), as demonstrations, not pins: a member's own envelope is
  served the seat's audit log.
- **The secret alone is not enough, and the relay holds the rest.** The holder must also connect
  from an endpoint the seat admits as a member; the seat tears down any other
  (`crates/proxenos-mesh/src/supervisor.rs:3176-3187`). The envelope's issuer is not tied to the
  connecting peer (`crates/proxenos-mesh-cert/src/envelope.rs:409-414`: no presenter argument;
  `crates/proxenos-daemon/src/stoa.rs:135-153`: the peer is used only for a deny's attribution). The coordinator's transport key lives on the relay, so the relay operator has
  such an endpoint. The exposure is therefore the company, or whoever compromises the relay,
  holding the coordinator's capability secret. Grant enforcement on or off makes no difference to
  the audit-log read: the spike ran it with enforcement off AND on, the latter with NO grant set
  installed; a run with a root-signed grant set installed is not run. The same run showed the
  issuer is not tied to the connection: one member's envelope was served over another member's
  connection (`owed/release-readiness/t13/89`).
- **Such a read is recorded, not prevented.** Each served audit read appends `mesh.a2a_served` to
  the serving seat's own chain, fail-closed, naming the issuer device and endpoint
  (`crates/proxenos-daemon/src/stoa.rs:247-275`). That is a detection fact, not a protection.
- **The assisted path does not guarantee that today.** `mesh-root compose-request --new <petname>`
  takes exactly one of `--mint` (it generates the new member's keys into `--artifacts` on the
  composing machine) or `--adopt` (the keys must already be there); either way the secrets sit on
  the composing machine (`spikes/iroh-mesh/src/compose_keys.rs:85-91`, `:144-160`, at beta-2
  `bcd2b08d`; `spikes/iroh-mesh/src/bin/mesh_root.rs:28-30`, `:98-99`, `:265-275` at
  `0b80ceda`). For an outside tester composed on a company machine, the coordinator's capability
  secret would sit on that machine. That would give a company machine the means to read a tester's audit log, which the
  zero-data-retention posture rules out.

Nothing is exposed today: no outside tester's mesh exists, and the test mesh's copy of the beta
coordinator's keys was removed from the composing Mac on 2026-11-11.

## What is owed

1. Until the phone-compose design's mechanism is ruled (its question on the relay coordinator's
   capability key), any outside tester's mesh follows the rule above.
   *2026-11-13: that question is ruled (operator ruling rr-compose-q4-1): the target is a
   coordinator with no capability key, the made-and-discarded key the fallback if the plan's
   survey finds a blocker. The rule above still holds until the chosen mechanism ships
   (rr-compose-path-3).*
   *2026-12-25: the operator chose the target (rr-operator-coord-keyless-1). The rule above now
   names it, and the made-and-discarded key is no longer a way to meet the rule.*
2. Close when the mechanism in use leaves the coordinator's capability secret on no machine but the
   tester's own, with a test that proves it discriminates: either the coordinator holds no
   capability key at all (the target, rr-compose-q4-1), or, as the fallback, the composer makes the
   key on the tester's own machine and keeps no secret half. A coordinator that already holds a key
   cannot be converted in place, so a mesh with one stays under the rule above.
   *2026-12-25: the fallback no longer closes this item, since the rule above no longer allows it
   (rr-operator-coord-keyless-1).*
3. The phone's line for a member with no capability key still says that the member can connect and
   use granted access. The operator dropped that sentence (rr-operator-coord-keyless-1). The app
   build that the first outside tester signs with has the shorter line.
   *2026-12-26: done, in the app and in `crates/proxenos-root-ceremony`. The line has new words: the
   member can only coordinate, and other machines refuse its other connections and any request
   issued in its name. A build that holds it is still to be made.*
4. The session for a tester's first mesh (`docs/beta/operator-runbook.md`, Part E) was read against
   the code and not run. Before the tester receives any build, the tester's proxd and desktop app
   come from a build that holds coordinator roles part 1 whole (DIST-18), and every other line of
   the list "Before outside distribution" holds for what the tester gets, except the points below.
   A run must still settle, before or in the first outside tester's session:
   - that a real phone signs the first request, and that the verifying tools accept its member list
     under the production policy (the repository's test signs with a software root);
   - that the beta relay's coordinator takes a new root's first member list in which it holds no
     capability key;
   - that the desktop app's Fleet pane shows the coordinator as connected only once the relay has
     accepted that list;
     *(Note, 2026-12-26: by the code the pane shows the connection before the list is handed in; the
     relay's own line shows that the list was taken (`docs/beta/operator-runbook.md`, Part E,
     step 6).)*
   - that the phone app's build matches this tree: the rows for a member with no capability key,
     and the shorter line of point 3;
   - how the request file reaches the phone from a Mac and from Linux.

   *2026-12-26: no spare phone is at hand, so there is no full dry run before the first tester
   (rr-operator-177-180). What needs no phone is tried first on one machine, with a root made in
   software: the example request, the verifying tools, `proxd join` and `proxd leave`. The first
   tester's guided session is the first to show the rest: that a real phone signs this request and the
   verifying tools accept its list, that the beta relay takes the list, that the Fleet pane shows the
   connection, how the file reaches the phone, and that the app's build matches this tree. The session
   ends at the first of these that fails (`docs/beta/operator-runbook.md`, Part E).*

   *2026-12-30: LLM Root Beta makes the requests for a first mesh itself, the relay's included
   (rr-operator-3544). So no request file has to reach the phone, and that point falls away. The
   other points stand.*

   *2026-12-31: what takes the place of the request file has not been seen on devices either: that a
   machine's identity reaches the phone from a Mac and from Linux, and that `proxd join` takes the
   join file that a real phone made. Both belong to the list above.*

## Related

- `owed/release-readiness/t13/83`: adding a member needs its private keys on the composing machine.
- Operator rulings rr-compose-path-1, -2, -3, -4 and rr-compose-q4-1 (the rulings ledger and its fragments).
