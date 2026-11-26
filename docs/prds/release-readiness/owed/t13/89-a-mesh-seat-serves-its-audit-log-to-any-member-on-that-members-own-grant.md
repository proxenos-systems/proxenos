# owed/release-readiness/t13/89 — a mesh seat serves its audit log to any member on that member's own grant

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Nothing for release. Triaged at the release-readiness close. Due before any mesh
> under one root can hold a member its owner does not control, other than a relay's coordinator
> (t13/85): a second person's seat, an organization's mesh (operator ruling rr-audit-read-1,
> 2026-11-12).
> **Filed:** 2026-11-15 — proxenos-cf, from rr-arbiter-session's reading while it fact-checked the
> phone-compose question batch; number assigned by proxenos-cf

## The gap

A mesh seat serves its audit log to another member when that member's request envelope wraps a
grant that covers the read. The grant is the member's own: nothing the root signed is consulted.
`owed/release-readiness/t13/85` covers who may hold a hosted relay coordinator's capability key;
this item is the serving side's rule, which t13/85 does not change.

Read from the code at origin/main `7fb7e168`; the first four are a checker's trace, read and
reported by rr-arbiter-session, and the rest it opened itself. **Two claims were later RUN** on
mac-dev against a real proxd (dialled on loopback; the throwaway seat bound all interfaces, as
proxd always does, gated only by admission) by the phone-compose host spike (its spike branch,
commit `8c40dc00`, `spikes/phone-compose/tests/loopback.rs`:
`the_door_between_machines_with_grant_enforcement_off` and `…_on`), as demonstrations, not
pins: a member's own envelope is served the seat's audit log with enforcement off AND on, and
the issuer is not tied to the connection (below).
- **Clause 5 checks the wrapped grant only against the operation:** it decodes, it is not
  `CapabilityIssue`, and it dominates the required grant (`crates/proxenos-kernel/src/stoa.rs:160-171`).
  It consults nothing the root signed.
- **No grant class covers an a2a read** (`crates/proxenos-grants/src/lib.rs:103-112`: SSH
  admission, SSH signing, inference egress, privileged command). So grant enforcement off or on,
  and an installed root-signed grant set, make no difference to it. The spike ran it under
  enforcement on with NO grant set installed; a run with a root-signed grant set installed, and
  a grant-plane denial shown beside the served read in the same run, are still not run.
- **The read returns the whole chain:** `QueryAudit` pages through it, up to 10,000 entries a
  request (`crates/proxenos-kernel/src/dispatch/mod.rs:124`).
- **The other a2a reads are narrower:** pool reads and mesh inference need `serve_inference = true`
  (default false) and reach only Local backends.
- **Every mesh seat serves it, with no switch:** the handler and its ALPN are installed on every
  seat (`crates/proxenos-daemon/src/main.rs:1834-1838`; `crates/proxenos-mesh/src/supervisor.rs:4951-4955`).
- **Only a member can ask, but any member's endpoint can carry any member's envelope:** the
  envelope's issuer is not tied to the connecting peer
  (`crates/proxenos-mesh-cert/src/envelope.rs:409-414`; `crates/proxenos-daemon/src/stoa.rs:135-153`),
  and only an admitted member endpoint can connect (`crates/proxenos-mesh/src/supervisor.rs:3176-3187`).
  RUN by the spike: one member's envelope was served over a keyless member's connection and over
  a third member's, and the seat's `mesh.a2a_served` rows named that issuer beside three
  different connecting endpoints (control: the same name under another key is `bad_signature`).
  So an admitted endpoint can CARRY any member's envelope given only that member's capability
  secret, where anyone else also needs an admitted endpoint. A coordinator with no capability
  key (t13/85's target) issues no request of its own, but its admitted endpoint keeps that
  carrier role.
- **Each served read is recorded, not prevented:** it appends `mesh.a2a_served` to the serving
  seat's own chain, fail-closed (`crates/proxenos-daemon/src/stoa.rs:247-275`).

In a single-owner mesh every member is the owner's, so the read crosses no owner boundary. The one
member that is not the owner's is a hosted relay's coordinator; t13/85 and the operator's ruling
rr-compose-path-3 cover that case meanwhile. The same reach belongs to any one compromised member
seat, which is this item's value beyond the coordinator case.

## What is owed

A seat requires something the root signed before it serves an audit read to another member.
Undesigned and unsized. Close with a test proved to discriminate: a member whose envelope wraps a
covering grant but holds no root-signed authority for the read is refused, and one that holds it is
served.

## Related

- `owed/release-readiness/t13/85`: the coordinator's capability key.
- `owed/release-readiness/t13/83`: adding a member without its private keys.
