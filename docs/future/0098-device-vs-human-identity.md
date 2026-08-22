# future/0098 — Device identity and human identity are one type

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Nothing. `UserId` is documented as the seat abstraction and
> multi-seat is additive by invariant, so nothing today is wrong — this records
> that the *human* and the *seat* are the same type, that a worked example of
> separating them exists, and the trigger at which the question becomes real.
> Not a proposal: no design is recommended here.
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment, which
> compared the two projects' identity models directly.
> **Trigger:** A second human — concretely, the first org attachment under
> ADR 0035, or the first shared seat. ADR 0035 is what makes this arrive: an org
> that revokes "a user's" privileges is naming a human, while every identifier
> the grant plane carries names a seat.

## The gap

`UserId` is the subject of a factor-signed grant (`subject_user`, tag 3), the
owner of a sandbox, and the seat abstraction the invariants call additive. One
type carries two ideas: *which human authorized this* and *which seat is this*.
While a fleet is one person's, they coincide and nothing is observably wrong.

They stop coinciding in three places, all of which ADR 0035 makes reachable:

- **Revocation granularity.** "Revoke Dustin's SSH access" and "revoke frigg's
  SSH access" are different operations. Today the grant plane can express the
  second precisely (`seat_device_uuid`) and the first only as far as
  `subject_user` reaches — which is a seat-scoped identifier wearing a human's
  name.
- **A human on several seats.** A person with a laptop, a desktop, and a phone
  is three enrollments. Nothing binds them as one human, so nothing can revoke
  the human.
- **A seat with several humans.** A shared build box has one `UserId` and
  therefore one accountable party, whoever actually acted.

ADR 0031 is deliberately orthogonal to this. It adds a durable *agent* principal
— which agent acted — and leaves the human/seat conflation exactly where it
found it. The two questions compose rather than substitute: "which human, on
which seat, through which agent" is three identifiers, and the tree has one and
a half.

## The worked example (nono)

nono separates them at the protocol level, and its own specification
(`docs/protocols/remote-attach-v1.md`) is explicit that the separation is
deliberate:

> *"Discovery authenticates a device and selects infrastructure; it does not
> prove human identity and does not authorize session listing or attachment.
> Those operations still require a separate human access token."*

The two identities have different roots, different lifetimes, and independent
revocation:

- **Device.** A locally generated software P-256 key, kept in the OS keystore
  (`nono-platform`) with a 0600 file fallback, bootstrapped by an
  operator-provisioned single-use enrollment token, and thereafter proving
  itself with a signed request envelope over a domain-separated canonical
  payload with bounded freshness and one-time request-ID consumption.
- **Human.** A browser device-authorization flow (`user_code`, 600-second
  expiry, bounded polling) yielding a revocable CLI token — explicitly *not* a
  copied session cookie.

What is worth borrowing is the *shape*, not the mechanism: two identifiers, two
roots, two revocation paths, and a protocol that states which one a given
operation actually authenticated. What is not borrowable is the human root
itself — nono's is a hosted account, which is the thing Proxenos does not have
and does not want (ADR 0035 decision 4).

## Why deciding now would be premature

The fleet is one person's. `UserId` is already documented as the seat
abstraction with multi-seat additive and zero-migration, so the additive path is
open and unforeclosed. Splitting the type before a second human exists would
mean inventing a human-root story with no user to validate it against, and the
hard part is not the split — it is what roots the human identity when there is
no account and no control plane to root it in. ADR 0035 answers that for
*organizations* (a hardware org key, ceiling-only) and deliberately does not
answer it for individuals.

The repo's own rule applies: no abstraction before a second implementer.

## What to look at when it fires

- Whether the human identifier is a new type or a role played by an existing
  one, and specifically whether `subject_user` keeps its meaning (a format
  question, therefore a per-class profile question under ADR 0029).
- Whether a human root is phone-rooted like everything else, in which case the
  phone already *is* the human identity and the gap is smaller than it looks —
  the missing piece being a binding from one human's phone root to several seat
  certs.
- What an org may name. ADR 0035 decision 7 forbids the org seeing seat state, so
  an org revoking "a user" must express it against something the seat can
  resolve locally without the org learning anything.
- `Requestor`, which by then carries `Session`, `Kernel`, `FleetPeer`, and
  (per ADR 0031) `Agent` — and still nothing that says which human.

## Related

- ADR 0031 — the agent principal; orthogonal, composes with this.
- ADR 0035 — the org root; the trigger, and the reason this is worth recording
  before it fires.
- `future/0038` — org key authority, where the hierarchical model would make
  the org the issuer of human identity rather than a ceiling over it.
- `future/0040` — the typed-`Requestor` note (partially landed): where the
  enum's variants are tracked, and still nothing that names a human.
- In `~/workspace/nono` @ `11fc2446`: `docs/protocols/remote-attach-v1.md` —
  the device/human split quoted above.
