# future/0075 — a durable seat `device_uuid` artifact

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. The reverse lookup is correct and fails closed; this
> is about a seat being able to say its own name when it is not currently
> bound, which today costs diagnosability rather than safety.
> **First flagged:** gortyn/1.1 Chunk C (2026-08-17), wiring the grant plane's
> three enforcement points.
> **Owner:** founder

## What the seat does today

A seat learns its own `device_uuid` by **reverse lookup**: it asks the
installed membership snapshot which device UUID is bound to this process's
transport `EndpointId`, and accepts the answer only when exactly one is
(`AuthorizedSet::sole_device_uuid_of`). Zero matches and a tie alike yield
`None`.

That is the right shape for authorization and is not what this entry proposes
changing. ADR 0029 decision 3's amendment states it: resolving backwards is
how a seat *finds* its name, and the forward re-proof through the same
snapshot is how it *earns* it. A wrong answer from the reverse path therefore
denies rather than authorizes.

## The gap

The seat has **no name at all** when the snapshot does not currently bind it:

- before the mesh supervisor's first snapshot install on a cold start;
- while a seat is out of the fleet (de-enrolled, mid-ceremony, or holding a
  snapshot that predates its own enrollment);
- on a mesh-less build, where the endpoint id is all zeroes by construction.

The consequences are all diagnostic rather than authorization-shaped, which is
why this is a refinement and not a defect:

- grant-set install **parks** — correct (scope verification is impossible
  without a name), but the log line can only say "no installed snapshot binds
  this seat's endpoint id", never "I am `…`, and the snapshot does not bind
  me". Those are very different debugging sessions, and the second one points
  at the ceremony rather than at the artifact.
- every verdict denies `subject_seat_not_member`, which is honest but does not
  distinguish "this seat was never enrolled" from "this seat WAS enrolled and
  something removed it".
- an operator reading a grant set cannot tell, from the seat, which records in
  it are addressed to that seat.

## The proposed shape

Write `<state_dir>/mesh/device-uuid` at enrollment — the point where the seat's
name is established by a ceremony that already knows it — and read it as the
seat's own identity claim. The reverse lookup then becomes **display-only**:
a cross-check that the durable claim still matches what the snapshot binds,
surfacing a mismatch as its own operator-visible state instead of as silence.

What must NOT change, and is the whole reason this is not simply better:

- **The durable file is a CLAIM, never an authorization.** `verify` must keep
  proving the name forward through the installed snapshot before reading any
  grant. A seat that can assert its own `device_uuid` from a file it owns is
  exactly the shape ADR 0029 decision 2 forbids as authority — the local root
  can edit that file, so treating it as proof would let a compromised seat
  name any member it liked.
- The artifact needs the same custody as the transport key beside it (0600,
  refuse a widened file), and the same first-use-creates semantics.
- A mismatch between the file and the snapshot is a real state that needs a
  decided behaviour — almost certainly "log loudly, trust the snapshot, deny"
  — rather than an assert.

## Considered and rejected: a mesh "who are you" echo protocol

Recorded because it is the intuitive answer and it is a dead end for *this*
problem — an IMDS-shaped service, but called to remote mesh hosts rather than
to the local box.

**It cannot solve the gap above.** The gap is a seat's knowledge of ITSELF
while the snapshot does not bind it, and a remote call is circular there: to
open a mesh stream at all a seat must pass the membership gate, which needs
the very enrollment it is missing. The seats that would need the answer are
exactly the seats that can reach nobody to ask.

**It would be a downgrade even where it does work.** "What is peer X's name"
is already answered offline, from the root-signed snapshot every member holds
(`AuthorizedSet::device_uuid_of` / `sole_device_uuid_of`). An echo would
replace a root-signed fact with an unsigned self-report — today a peer cannot
lie about its name because it is not the one telling you — and would put a
network round trip on a path ADR 0029 decision 3 requires to be offline. It is
also the shape decision 2 forbids as authority: a requester-asserted verify
input.

**Where a machine-info read WOULD belong**, if some other need earns it: the
existing a2a request/response vocabulary (`query_audit`, `query_pools`),
envelope-gated with `FleetPeer` attribution — not a new ALPN. Anyone taking
that path must first read `GrantObserve` trigger (2) in the phase-1 PRD and
`## Factor-signed grant plane` here: adding a read op FAILS OPEN, because
a2a's rule that each op's envelope must dominate the same grant its local gate
demands would mechanically hand the new op `SystemMetadata`, giving every peer
already holding a `query_audit` envelope the new data with no new
authorization decision anywhere.

**The IMDS comparison, stated precisely so it is not mis-transferred.**
IMDSv2's mitigation (a session token via `PUT`, plus a hop limit) defends
against SSRF from a workload running ON the instance — an unauthenticated
local endpoint a confused proxy can be tricked into reaching. The mesh has no
such caller: every connection is mutually authenticated TLS 1.3 behind the
membership gate, so IMDSv2's mechanism would be defending against a threat
that is already structurally absent. The surface in Proxenos that genuinely
has IMDS's shape is **sandbox → daemon**, where the IMDSv1 trap is already a
named invariant (the host listener's one key names no caller, and it never gains
seat/RBAC logic; the shared socket is never bind-mounted into a sandbox). A
mesh-facing echo is therefore not dangerous so much as useless — but the local
one someone would add next "for symmetry" is exactly the thing that invariant
forbids.

Adjacent prior art already in the tree, for the "what does this seat offer"
question that an echo would otherwise be reinvented to answer: mDNS/DNS-SD TXT
records at discovery, and the coordinator directory's advisory service-strings
(`presence`, `a2a`, `inference`) — neither of which requires anyone to assert
an identity.

## Why it is deferred

It buys no authorization correctness, and the enforcement work it would have
helped debug is already written. The moment it earns its keep is the first
time an operator debugs a parked grant set on a seat whose enrollment is in
question — which has not happened yet, because the fleet re-enrolled cleanly
at epoch 18. Doing it before then would be designing the mismatch semantics
against an imagined incident rather than an observed one.

Related: [ADR 0030](../decisions/0030-device-identity-returns-to-uuid.md)
(device identity is phone-minted and permanently bound to first enrollment —
the fact this artifact would cache), and ADR 0029 decision 3.
