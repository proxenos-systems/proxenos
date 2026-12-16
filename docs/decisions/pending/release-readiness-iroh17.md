| Id | Date | Decision |
|---|---|---|
| rr-946-review-1 | 2026-12-15 | Spent. Arbiter: triage of the iroh 1.7.0 PR's first review, ten findings, none major: no code, test or tool change. A redial that can leave a half hello holding its source's place is filed as owed t9/139, because its fix is admission-path work with its own design and splices; the runs the review found uncited are in the final cited batch, and the new record names the changed counts in T9d's three pins. |
| rr-946-freeze-1 | 2026-12-15 | Spent. Arbiter: the final cited batch's nine predictions and five splice patches are frozen by hash at 1cc2d330 before its first run, each patch checked to apply there with no offset. |
| rr-iroh17-c3-1 | 2026-12-15 | Arbiter: the interop matrix's re-pin to 1.5.0 and 1.7.0 also checks, on both ends of every cell, the key exchange group the handshake agreed, read by one code path that builds on both versions, with no cargo feature and the lock reader untouched. [§](#rr-iroh17-c3-1--the-interop-matrix-checks-the-agreed-group) |
| rr-iroh17-normative-1 | 2026-12-15 | Operator, approving the arbiter-reviewed wording by name: the iroh floor in invariants.md's iroh bullet and in the mesh rules' headline becomes 1.7.0, with what 1.7.0 adds and the two pins that hold it, the relay page list is stamped iroh-relay 1.7.0, and the spin test's 1.7.0 result is added from its cited run. [§](#rr-iroh17-normative-1--the-iroh-170-floor-in-the-normative-texts) |
| rr-iroh17-pin-1 | 2026-12-15 | Operator and arbiter: the post-quantum key exchange is pinned by reading the agreed group from real handshakes, on the mesh endpoint and on agora's relay TLS; noq becomes a test-only dependency for the type the read needs, moving with iroh's version. [§](#rr-iroh17-pin-1--how-the-post-quantum-key-exchange-is-pinned) |
| rr-iroh17-refused-1 | 2026-12-15 | Arbiter: with iroh 1.7.0, one dial refused over its source's share can count twice in the per-source cap's refused counter; the four tests that counted exactly one take one or two, the counter's doc says why, and the bump's commit is re-made with that change before it is pushed. [§](#rr-iroh17-refused-1--a-refused-post-quantum-dial-can-count-twice) |
| rr-iroh17-locks-1 | 2026-12-15 | Arbiter: the iroh 1.7.0 bump also moves rustls-webpki and webpki-roots in the iroh-mesh spike's lock, to the versions the workspace lock holds, and moves the context-delta spike's lock to iroh 1.7.0, since its harness takes proxenos-ipc by path. [§](#rr-iroh17-locks-1--two-more-locks-move-with-the-iroh-170-bump) |
| rr-iroh17-plan-1 | 2026-12-15 | Operator and arbiter: the mesh moves to iroh 1.7.0 and its default post-quantum key exchange on ring, adding RustCrypto's ml-kem and seven other crates transitively; the relay's TLS takes iroh-relay's provider; relay protocol v3 stays off as an owed item; the 1.7 rollout is its own later step, relay first. [§](#rr-iroh17-plan-1--iroh-170-with-post-quantum-key-exchange-by-default) |

### rr-iroh17-c3-1 — the interop matrix checks the agreed group

- **Date:** 2026-12-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The interop matrix is re-pinned to iroh 1.5.0 and 1.7.0. Should it also check the key exchange group each cell agrees, and how, given that the matrix's build script already reads its lock by hand and must not grow?
- **Decision:** Yes, on both ends of all 16 cells: the post-quantum hybrid when both ends run 1.7.0, X25519 otherwise, each group compared as a whole token. One code path reads the group on both versions, which both expose; no cargo feature, no optional dependency and no change to the build script. A wrong group fails its cell once; a connected cell with no group read is an instrument fault; a failed dial stays a failed cell. Two splices prove it, one that really agrees X25519 and one that drops the acceptor's group line.
- **Why:** Both iroh versions already give the handshake data and noq's type carries the agreed group, so the simpler shape loses nothing.
- **Supersedes:** none

### rr-iroh17-normative-1 — the iroh 1.7.0 floor in the normative texts

- **Date:** 2026-12-15
- **Decided by:** operator, approving by name the wording the arbiter reviewed (the builder's draft)
- **Status:** in force
- **Question:** The iroh 1.7.0 move makes invariants.md's iroh bullet and the mesh rules' headline untrue: both state a 1.5.0 floor, the bullet quotes a 1.5.0 caret and dates the relay's public page list to iroh-relay 1.5.0. What do they say now?
- **Decision:** Both texts take a 1.7.0 floor and name 1.7.0's default post-quantum key exchange; the bullet names the two pins that hold it, places upstream's path-open guard in 1.4.0 through 1.7.0, quotes a 1.7.0 caret, and stamps the unchanged page list iroh-relay 1.7.0. The spin test's result on 1.7.0 joins its list once the cited run exists.
- **Why:** A re-read of iroh 1.7.0 found the page list and the guard unchanged, and an uncited run of the spin test passed on 1.7.0 before the wording went to the operator, so the text they approved already held.
- **Supersedes:** none

### rr-iroh17-pin-1 — how the post-quantum key exchange is pinned

- **Date:** 2026-12-15
- **Decided by:** operator (the test-only noq dependency) and arbiter (the pins' design)
- **Status:** in force
- **Question:** iroh 1.7.0 does not make the agreed key exchange group public. How does a test show that two 1.7 endpoints, and a seat and agora's relay, agree on X25519MLKEM768?
- **Decision:** The mesh pin downcasts the connection's handshake data to noq's rustls type and reads the agreed group on both ends, failing by name if the downcast or the group is missing; noq is a dev-dependency only, with default features off and rustls on, at a version that moves with iroh's. The relay pin builds agora's relay TLS on one named provider function and reads the group a 1.7 seat's provider agrees with it. Each pin is proved by a splice that removes the hybrid, run uncited first.
- **Why:** Reading the agreed group, not the offered list, is what shows the exchange took place.
- **Supersedes:** none

### rr-iroh17-refused-1 — a refused post-quantum dial can count twice

- **Date:** 2026-12-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** After the iroh 1.7.0 bump was committed, four tests of the per-source connection cap failed: each counted exactly one refusal for one refused dial and read two, sometimes one. The post-quantum ClientHello spans two QUIC Initial datagrams, and once the first is refused the second starts a new attempt that is refused and counted again. The refusal still holds and nothing is handshaked. Is the product code changed, or the tests, and where does the change land?
- **Decision:** The product code stays. The four counts take one or two per refused dial, everything else in those tests stays exact, the counter's doc says one dial can count twice, and the cap's doc names the one real edge: a place freed between the two datagrams lets the second take it as a half hello until the handshake deadline. A splice that drops the count must turn all four red. The bump's commit, not yet pushed, is re-made with the change so that no commit in history is red.
- **Why:** Only tests read the counter; the cap decides on live connections, which a refusal never changes, so it cannot trip early.
- **Supersedes:** none

### rr-iroh17-locks-1 — two more locks move with the iroh 1.7.0 bump

- **Date:** 2026-12-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The iroh 1.7.0 bump's lock moves turned up two not in its plan: the iroh-mesh spike's lock also needs newer rustls-webpki and webpki-roots, which tokio-rustls-acme 0.11.0 requires, and the context-delta spike's lock no longer resolves at iroh 1.5.0, because its harness takes proxenos-ipc by path and so inherits the workspace's 1.7.0 floor. Are both accepted?
- **Decision:** Yes. The spike's two crates move to the versions the workspace lock already holds, so no release enters the repository that main lacks; the context-delta lock moves to iroh 1.7.0 and gains only the crates the operator approved. url and form_urlencoded move in five locks: in Cargo.lock and spikes/iroh-mesh because tokio-rustls-acme 0.11.0 requires url 2.5.9 or later, and in the ssh-agent-broker fuzz, ios/mesh-cert-ffi and spikes/piv-approval locks because check-lockfiles.sh holds every lock that builds proxenos-grants to Cargo.lock's url/IDNA stack. Two crates leave the three locks that move to iroh 1.7.0: sorted-index-buffer, which only noq-proto 1.5.0 used, and opaque-debug, which only ghash 0.5.1 and polyval 0.6.2 used.
- **Why:** Both moves are forced by the bump, and neither adds a crate beyond the approved list.
- **Supersedes:** none

### rr-iroh17-plan-1 — iroh 1.7.0 with post-quantum key exchange by default

- **Date:** 2026-12-15
- **Decided by:** operator (the new crates) and arbiter (the plan)
- **Status:** in force
- **Question:** Moving the mesh from iroh 1.5.0 to 1.7.0 turns on its default post-quantum key exchange (X25519MLKEM768 on ring), which adds RustCrypto's ml-kem and seven other crates to the lock, all transitive. Is the bump built that way, with the relay's own TLS following, and how is it rolled out?
- **Decision:** The operator approved the new crates, with ml-kem at 0.3.7. The relay's TLS takes iroh-relay's default provider so the relay leg negotiates the hybrid too; relay protocol v3 stays off and becomes an owed item; the interop matrix is re-pinned rather than replaced; the MSRV is checked by a build on Rust 1.91. The 1.7 rollout is its own step after the relay redeploy already owed: the beta relay, then the production relay, then the seats one at a time.
- **Why:** Upstream's source shows 1.5 and 1.7 interoperate in both directions, on relay protocol v2 with an X25519 fallback, so the mixed period is safe; direct connections, the operator's standing priority, already have their fix on main and should not wait for this bump.
- **Supersedes:** none
