# proxenos-agora

The Proxenos **base coordinator** (byzantion/2.1, [ADR 0010]): the embedded
mesh relay, membership distribution over the frozen `SignedSnapshot` format,
and the advisory NodeAddr directory — ONE component, roles config-toggled. A
pure relay and a relay-less LAN coordinator are both just configs.

**Coordinator-only mode is the formalized LAN-only membership-distribution
answer** (byzantion/5.4, `future/0043` §6): a `[coordinator]` section with no
`[relay]` runs membership distribution with zero relay infrastructure. Since
byzantion/5.4 ([ADR 0020]) the coordinator SERVING half is the shared
`proxenos_mesh::coord_server` implementation — proxd embeds the same code
behind `[mesh].serve_coordinator`, so any seat can serve coordination; this
standalone persona remains sufficient for every deployment shape, and the
RELAY half stays here permanently (the public box runs a component with no
credentials, no sandboxes, no capability engine).

**Distribution + naming, never enforcement, never a signer.** Agora holds no
root key and no device keys (only its own transport key). It verifies ingest
against its pinned anchor as *hygiene* — every consumer re-verifies every
snapshot against its own pinned root under its own explicitly-chosen policy
(H9). The relay half's admission gate and the coordinator half's served
snapshot share ONE verified `Arc<RwLock<AuthorizedSet>>`, in lockstep by
construction.

**Zero-Data-Retention.** Received membership/directory state is RAM-only —
the crate has no persistence API. Boot state is a read-only,
deployment-authored snapshot file (re-read on SIGHUP; the service never
writes it). Restart ⇒ deny-all until re-fed by the deploy channel. The
operational event stream (JSONL) is deployment-configurable; a strict-ZDR
deployment ships it off-box or disables it. Disabling it is only half the
mitigation, because every event is also traced. The journal subscriber
(`src/logging.rs`, `future/0188`) holds three lines no `RUST_LOG` can move:
below `error`, only agora's own targets reach it (an allow-list; iroh and its
network stack write peer addresses into their own warnings); no line prints a
span's fields (iroh's `conn` span carries the client's IP and port); and a
line prints only the fields named in `JOURNAL_FIELDS`, an allow-list of
identity-free names (counts, outcomes, agora's own configuration, its own
`coordinator_id` and its own certificate's dates). A device or slot id
(`peer`, `endpoint_id`, `slot`, …) is never listed, so no field carries one
into the journal, nor does a field a future line adds until someone lists it
(an id written into a message's text is not caught, `future/0188`). Access
events also trace at `debug`. Changing any of this is a rebuild: there is no
runtime override, by design (the identifying build for the operator's own
relays is release-readiness T8.6's).

**The box clock must be synced before agora starts.** Every install verifies
each member cert against this box's clock. That check refuses:
- a cert whose `not_after` has passed;
- since release-readiness T8.3, a cert expiring beyond the 90-day
  remaining-life ceiling (plus the one-day clock-skew allowance) past the
  clock.

A clock far behind, such as a boot that reads 1970 before time sync, drops
every member at the boot install for the ceiling. Like a seat, agora heals
that on its own for certs minted with `not_before = 0`, as Root mints them:
each sweep tick re-verifies the installed bytes once the clock would admit a
dropped cert, so the members return within one `sweep_secs` (agora's
top-level config key, default 2 s, clamped ≥ 1) of the clock syncing. A cert
with a later `not_before` is dropped as not yet valid at such a clock, and
that does not heal.

A clock far ahead drops every member as expired instead, and that does not
heal. The same holds for a forward step while a ceiling heal is pending: the
heal rebuilds at the stepped clock, as a restart at that clock would. No member can deliver a fix, because every member channel into it is
membership-gated: the coordinator closes a non-member, and a boot-seeded slot
never warms. Recovery from a clock that was ahead is one of two things:
- restart agora once the clock is synced;
- deploy a boot file with a GREATER epoch, then SIGHUP.

A SIGHUP of the same file does nothing: identical bytes are already current.
The box contract that prevents both:
- agora's system unit orders `After=` and `Wants=time-sync.target`;
- a wait unit is enabled, so that the target means "synced":
  `systemd-time-wait-sync.service` for systemd-timesyncd, or
  `chrony-wait.service` for chrony. Without one, `time-sync.target` is
  reached before the clock syncs.

Everything is behind the `mesh` feature — ON by default since 2026-08-07 (the
ADR 0015 addendum; this crate carries its own `default = ["mesh"]` because
nothing depends on it, so the daemon's default can't reach it via feature
unification). The default `--workspace` gate builds and tests it; plain
per-crate invocations work too:

```
cargo nextest run -p proxenos-agora
cargo clippy -p proxenos-agora --all-targets -- -D warnings
cargo run -p proxenos-agora -- --config agora.toml
```

Minimal relay-role config (`verifier_policy` absent = `Production`):

```toml
root_pub = "/etc/proxenos-agora/root-pub.sec1"
boot_snapshot = "/etc/proxenos-agora/snapshot.bin"
events_jsonl = "/var/lib/proxenos-agora/events.jsonl"

[relay]
http_bind = "0.0.0.0:3340"

[relay.tls]
https_bind = "0.0.0.0:443"
domain = "relay.example.org"
contact = "ops@example.org"
prod_acme = true
cache_dir = "/var/lib/proxenos-agora/acme"
```

With `[relay.tls]` set, the relay also serves QUIC address discovery on UDP
port 7842 at `https_bind`'s IP address; with `0.0.0.0` that is IPv4 only. The
box's firewall must allow UDP 7842 inbound, with a per-source limit on new
flows. agora does not start if it cannot bind UDP 7842 on that address. A
plain-HTTP relay serves no address discovery.

**A TLS relay checks the certificate it serves.** With `[relay.tls]` set,
iroh-relay orders and renews the certificate itself: a failed order writes an
`error` line under `iroh_relay::server`, and the journal shows no line for a
successful one, which iroh-relay logs at `debug`. So agora connects to its
own HTTPS listener 10 minutes after it starts and every 6 hours after that,
reads the dates of the certificate it is serving (never the ACME cache, which
holds the private key), and writes these lines under `proxenos_agora::cert`:
- `info` "served certificate", with `not_before`, `not_after` and `renew_at`,
  at the first check and whenever the dates change, so a renewal shows as a
  new line;
- `warn` "certificate renewal overdue" once the renewal point (`renew_at`, a
  third of the certificate's lifetime before `not_after`, when iroh-relay's
  ACME client orders) is 24 hours past, sooner for a certificate that lives
  under 6 days; from 7 days before `not_after` the same line is an `error`. A
  certificate with at most 7 days left when its renewal becomes overdue, as
  a short one can have, reads `error` at once, with no `warn` first;
- `error` "served certificate has lapsed", and `warn` "served certificate is
  not yet valid";
- `warn` "certificate check failed", with a `reason` and the check's `error`
  text, when the read fails. The relay keeps serving.

Every line but "served certificate" repeats at every check while it holds:
the overdue, lapse, not-yet-valid and failure lines. The first check waits 10
minutes after each start, so a relay that restarts more often than that runs
no check. A plain-HTTP relay has no certificate and runs no check. A relay has
the check once it is redeployed from a build that carries it.

**Those lines warn no one unless something reads them.** A deployment that
wants the warning needs one of: an alert to a person on any
`proxenos_agora::cert` line at `warn` or above, and on iroh-relay's ACME
`error` lines; or a check from outside the box that reads the certificate on
the relay's public name and port 443 at least daily and alerts at the same
points. Without one of them the lines can only be read after the fact.

A checker that disconnects right after the TLS handshake, without sending a
request, can make iroh-relay write a `failed to handle connection` error line.
A proof run of this change measured such a connection counted as errored:
splice S7 in owed t8/16 drops the request, and under it iroh-relay's errored
count read 1 (`20261127-003734Z-40278-000000`). The line itself is read in
iroh-relay's source, not seen in a journal, and a checker that closes TLS
cleanly was not tried. Run the checker once, read the relay's journal, and keep
any alert on error lines from firing on it.

Once a relay a seat uses serves QUIC address discovery, which an agora relay
does only after it is redeployed from this release with `[relay.tls]` set and
UDP 7842 open, the addresses the seat advertises include its public address
and port. A device can be sent those addresses once its connection to the
seat completes the handshake, which is before the seat refuses a non-member.
A seat running this release leaves a dial that a relay attributes to a
non-member unanswered before the handshake, so a device that reaches it only
through a relay learns none of them (owed release-readiness t8/11); a seat
that predates this release still sends them. A direct dial still completes
the handshake: a device that reaches one of the seat's addresses and its
port, on the same local network for instance, needs nothing else of the
seat's; it learns the seat's endpoint id in the handshake and can still be
sent the others, public ones included (owed t8/13, from a code read of iroh
1.5.0). And a device on the seat's relay that holds the seat's endpoint id
can still tell from a crafted packet that the seat is online (owed t8/15).
Endpoint ids are known to current and former members, to
the relay's operator, to devices on the local network of a seat that announces
itself, and to anyone holding a record that lists them. Two cases are
realistic: a removed member, whose old membership snapshots list every
member's endpoint id; and a device that has shared a local network with a seat
that announces itself, which a seat does by default on every platform except
macOS. How long a relay still admits a removed member's device depends on what
the relay holds: a relay that keeps no membership and checks admission only at
connect (the free relay tier) admits the device until its certificate expires;
a relay that holds the mesh's membership disconnects it once it installs the
snapshot that removes it, unless it also serves another mesh the device
belongs to.

Spec: `docs/prds/byzantion/phase-2-fleet-coordination.md` (the 2.1 milestone
section is the executable spec); normative rules in
`docs/architecture/invariants.md` → "Mesh coordinator & device identity".

[ADR 0010]: ../../docs/decisions/0010-coordinator-open-closed.md
[ADR 0020]: ../../docs/decisions/0020-embedded-coordinator-serving-in-proxd.md
