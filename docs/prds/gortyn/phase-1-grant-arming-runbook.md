# gortyn/1.1 — arming the grant plane (runbook)

How an operator takes a seat from `enforce = "off"` (the default, and the
posture every seat ships in) to `enforce = "on"`, and how to get back. The
naming twin of
[`phase-1-transition-ceremony-runbook.md`](phase-1-transition-ceremony-runbook.md),
but this is not a flag-day: arming is per seat, reversible in seconds at the
first two tiers, and deliberately staged so the expensive failure is found
while the seat is still serving every request.

The plane is ADR 0029; the enforcement points are the hosted-inference egress
arm, `proxenos/ssh/1` admission, and the ssh-agent signing path.

## 0. Contract

- **Audit mode is a REQUIRED step for a seat with a NON-local-sovereignty
  backend, not an optional one.** §3. Skipping it there is the single most
  likely way to turn a correct-looking grant into a total outage, and the
  reason is structural — see §2's `endpoint_host` triple. An all-local,
  ssh-only seat has no `endpoint_host` to mismatch and arms directly, WITH the
  positive control at `on` (§4). *Scoped 2026-09-15 (gortyn/3.4, lens 3).*
- **No posture changes ssh ADMISSION.** A serving seat evaluates and enforces
  admission identically at `off` and `on` (gortyn/2.4 recorded its real-fleet
  posture at `off`); `audit` WIDENS it — an uncovered member dial is admitted
  advisory and revocation teardown is suspended. The admission stop is
  `serve_ssh = false` + restart; an authorization change is tier 3 (§5).
- **`enforce` is per seat**, resolved from `<state_dir>/config.toml`'s
  `[grants]` table at startup. There is no fleet-wide arm and no remote arm:
  a set is signed once for the fleet, but each seat decides what it does with
  a verdict.
- **Arming without a `[mesh]` table is a startup REFUSAL, not a warning.**
  Every class requires current fleet enrollment (ADR 0029 decision 3), so an
  unenrolled seat could only ever deny. Honour the intent or refuse it loudly.

  **Update (2026-12-29, #1172):** `join.toml`, the settings file that
  `proxd join` writes, turns the mesh on too. So this refusal comes only when
  there is neither a `[mesh]` table nor a `join.toml`.
- **Nothing here changes what is authorized.** Posture decides whether a
  verdict is enforced; only a newly signed set changes the verdict itself, and
  only the phone can sign one.
- **A change of posture takes effect at daemon restart.** `[grants]` is
  launch-defaults only, like the rest of `config.toml`. **A seat you reach
  over the mesh restarts DETACHED:** an `ssh <seat>.mesh` (or `-mesh` alias)
  session rides that seat's own daemon, so the stop cuts it, and a
  `selfhost stop` then `selfhost start` typed there never reaches the start
  (gortyn/4.6: odin-dev, finished at its console). Run the pair as one job
  that outlives the session — `nohup sh -c 'selfhost stop; selfhost start'
  >restart.log 2>&1 &`, or inside tmux — or restart from a LAN or console
  session, then reconnect.
- **Setting `[mesh] serve_ssh_agent = true` turns every installed `ssh-signing`
  record naming a PEER requester into live authority — review them FIRST.**
  §4a. It applies at every posture: a peer's verdict is enforced at `off` too.

## 1. Preconditions

1. The seat is an enrolled fleet member under the current epoch — it resolves
   its own `device_uuid` from the installed snapshot. A seat that cannot name
   itself authorizes nothing (`subject_seat_not_member`), whatever its grants
   say.
2. `[grants].set_path` resolves to the delivered artifact
   (default `<state_dir>/mesh/grant-set.bin`).
3. The seat's clock is sane. Every window in the plane is unix seconds against
   the wall clock.

## 2. Compose the set

The phone signs; this section is about getting the *content* right, because a
wrong binding renders on the approval screen as a perfectly correct grant.

### The `endpoint_host` contract (inference-egress)

An `inference-egress` binding matches the backend's endpoint host by
**equality**, against a string the daemon derives independently from the
registered `endpoint_url`. The derivation is three rules, and the phone must
compose to exactly these:

1. **the URL's host only** — never the scheme, path, or userinfo;
2. **lowercased**;
3. **no port, and no brackets on an IPv6 literal.**

So `https://API.Example.com:443/v1` derives `api.example.com`, and
`[::1]:8080` derives `::1`.

A one-character disagreement between what the phone signed and what the seat
derives is a **silent, total hosted-inference outage** that renders as a
correct grant on every screen that shows it. Nothing in this tree has ever
evaluated that binding against a live pool registry. This is the whole reason
§3 is mandatory.

### Sizing `use_count`

A counted grant's budget is spent **per ATTEMPT, not per client request.** A
failover chain that walks two hosted candidates spends two uses for one
request the client saw succeed once. Size against the attempt count the
routing engine can produce, not against expected traffic, or a budget meant
to last a week is exhausted in an afternoon and the seat starts refusing.

The spend is committed inside the verdict, so it is not refunded when the
attempt fails downstream.

## 3. Audit mode — REQUIRED for a non-local backend

Required whenever the seat's pool registry carries a backend whose
sovereignty is not `local` (the inference-egress class is where a silent
`endpoint_host` mismatch lives) — at arming AND again when such a backend is
added to an armed seat later. Read the registry before deciding
(`proxenos-test-client pool list` or the Pools pane; oMLX registers `local`).
An all-local, ssh-only seat skips this section: what `audit` would catch on
the signing class it cannot catch — see §4's positive control.

Set `enforce = "audit"`, restart, and leave it there long enough to exercise
every class the set covers.

```toml
[grants]
enforce = "audit"
```

Never soak an allowance at `audit` first: it spends a use per would-be ask.

In this posture the seat computes the whole verdict, writes it to the audit
chain with `advisory = true`, and **serves the request anyway**. A denial that
would have happened appears as a row instead of an outage. An `advisory` row
can never be misread as a refusal that occurred — that is what the field is
for. The mesh sweep is advisory too: an audit seat never closes an admitted
ssh connection for lost grant coverage, so nothing an audit seat admitted
flaps while you read the rows.

What to look for in the chain:

- `grant.denied` rows with `advisory = true`. Every one of these is a request
  that would have been refused. Read `reason`, `class`, and
  `enforcement_point`.
- A `grant.denied{no_matching_grant}` on `inference_egress` for traffic you
  expected to authorize is the `endpoint_host` mismatch above, most of the
  time.
- `grant.allowed` rows with `counted = true` tell you the budget is actually
  being drawn, and how fast.

**Do not arm until the advisory denials are the ones you intend.** If they are
not, the fix is a new signed set (§5 tier 3), not a posture change.

## 4. Arm

```toml
[grants]
enforce = "on"
```

Restart. From here a signing or egress denial is a refusal: the egress arm
returns a failure the router treats as failover-eligible, and the signing path
refuses to sign. ssh admission does not change — it refused an uncovered
stream at `off` already (§0).

**The socket rides the arming restart (gortyn/3.4 lens 3, H2/H3).** On a seat
whose door forwards to a real upstream agent, write `ssh_agent_socket` (an
ABSOLUTE path) in the SAME restart as `enforce = "on"`, never in an earlier
one: at `off` the signing path computes no verdict, so a configured socket is
an UNFILTERED signing oracle to every brokered sandbox — the operator's
commit-signing keys included. The binary must already accept the key (any
build before `72a7709`, 2026-09-07, refuses `ssh_agent_socket` as unknown and
will not start — the `0.25.0` close `ddd6922` predates it), so promote the
build BEFORE the config edit, and keep a copy of the prior `config.toml`.

**Then the positive control, before anything else runs at `on`:** one served
SIGN with the intended key through a brokered sandbox —
`agent.request{outcome: served}` with an adjacent
`grant.allowed{class: ssh-signing, advisory: false}` and
`identities_answered == 1`. A mis-composed signing grant (wrong fingerprint,
wrong subject, lapsed window) fails SILENTLY at `on`: the uncovered key is
filtered from the identities answer and refused by the pre-check with NO
`grant.denied` row, and the client sees only `Permission denied (publickey)`.
The control is what turns that silence into a withheld-count row you can
read.

### 4a. Before setting `serve_ssh_agent`

(This section named the key `serve_agent`, and quoted log lines that began
`serve_agent`, until release-readiness t13/104 renamed it; this note is of
2026-11-27. A seat whose config still holds the old key refuses to start, with
an unknown-field error naming `serve_agent`.)

**Setting `[mesh] serve_ssh_agent = true` turns every installed `ssh-signing`
record that names a PEER requester into live authority, in one restart.** Those
records were approved on the phone while this dimension was inert, and the
phone's rendering cannot yet show a requester subtitle. Review them before the
restart, not after.

**This step applies at every posture, `off` included.** A peer's `ssh-signing`
verdict is enforced whatever `enforce` says — it is a property of the requester
type, not a posture read — so `enforce = "off"` does not hold this back and
`audit` does not make it advisory.

Three reads before the restart, and one after. The first two say what is
installed; the third says what the named seats can do with it.

**1. What is installed, on the screen.** The app's Grants pane (tag 99) renders
the installed set, every record's semantics included. There is no CLI for it:
`proxenos-test-client` has no `grants` verb as of gortyn/4.4.

**2. What is installed, from the artifact.** In a checkout of the code repo,
verify the file offline and read the records back (§5 of the ceremony runbook,
pointed at the INSTALLED artifact):

```sh
cd spikes/iroh-mesh
cargo run --example verify_grant_set -- \
  <state_dir>/mesh/grant-set.bin <root-pub.sec1> <this seat's device uuid> \
  > ~/grant-evidence/verify-installed.json
```

The records you are reviewing are this seat's `ssh-signing` records with a
non-empty `binding.requester_device_uuids` — the same three conditions the
daemon applies before it warns (class, `seat_device_uuid`, `subject_user`):

```sh
# SEAT: this seat's device uuid (§1). SUBJECT: the subject user the records
# were composed for. They are the two values the daemon itself compares.
jq --arg seat "$SEAT" --arg subject "$SUBJECT" '
    [.records[]
     | select(.class == "ssh-signing")
     | select(.seat_device_uuid == $seat and .subject_user == $subject)
     | select(.binding.requester_device_uuids | length > 0)
     | {grant_id,
        requesters: .binding.requester_device_uuids,
        keys: .binding.key_fingerprints,
        kinds: .binding.kinds,
        human_in_loop, not_before_unix, expires_at_unix}]' \
  ~/grant-evidence/verify-installed.json
```

A record whose window has already CLOSED is not warned about below; a
SCHEDULED one, whose window opens later, is — it can become live without
another install or another restart.

**Cross-check the file against what the daemon actually has**: the installed
set lives in the daemon's memory for the life of the process (§6), so a file
copied in since the last install is not yet authority, and a file replaced by
hand is not either. Compare `seq` in the JSON with the newest
`grant.set_installed` row:

```sh
proxenos-test-client query-audit --kind grant.set_installed --limit 10000 \
  | jq '.[-1] | {sequence, timestamp, seq: .payload.seq}'
```

`query-audit` returns the OLDEST matching rows first and stops at `--limit`,
so a small limit shows the oldest installs, not the newest. Ask for the
server's cap (10,000) and take the LAST element. A seat past 10,000 installs
pages with `--since <the last row's sequence>` until a page comes back
shorter than the limit. (This step read `--limit 200 | tail` until the
gortyn/4.6 review, F-81, which was stale past 200 installs.) If the two disagree,
resolve that before touching `serve_ssh_agent` — the read-back below describes the
daemon's set, not the file's.

**3. For each named requester seat, whether its own host agent door is on.** A
requester row authorizes the SEAT, not a person on it: anything that can reach
that seat's host agent door asks with the seat's authority, and this seat
cannot tell those requests apart. On each named seat:

```sh
test -S "$(sed 's/\.sock$/-agent.sock/' <state_dir>/socket-path)" \
  && echo "host agent door OPEN on this seat"
```

That path is the daemon's IPC socket's SIBLING in its runtime directory —
`<dir>/proxenos-<uid>.sock` gives `<dir>/proxenos-<uid>-agent.sock` — and it
is not under the state directory. (`<state_dir>/socket-path` is what proxd
writes its listen path into; the command substitution drops its trailing
newline.) A socket there means that seat's proxd is running with
`ssh_agent_forward_seat` set, and every process at that seat's uid can ask this
seat to sign, indistinguishably from its operator.

This is a point-in-time reading, and nothing here reports it back: a seat's
door can be opened later, by anyone at that seat's uid, without this seat
learning of it. What you are deciding is whether the seat, not the person, is
one you authorize.

**4. Restart, and read the WARN lines back.** One line per installed
`ssh-signing` record naming a peer requester, at WARN, on the `grants` target:

```
serve_ssh_agent: this ssh-signing record names a PEER requester — within its
validity window, any principal on that seat can ask for these keys
```

Each carries `grant_id`, `requesters`, `keys`, `kinds`, `users`/`any_user`,
the destination fields, `human_in_loop`, the window, and `valid_now`. **They
must match the list you reviewed, one for one.** Three other shapes are not
that list and mean the review has not happened yet:

- `serve_ssh_agent is set but NO grant set is installed`, with no
  `grant_set_installed … source=file` line after it — the set has not landed
  (or the first poll tick has not run). Review once it does. The same line
  followed by that install is the normal startup order, not this case: at
  gortyn/4.6 both seats logged it (then as `serve_agent is set ...`) 14–57 ms
  before the file-sourced install and their per-record WARNs.
- `serve_ssh_agent is set but this seat resolves no device_uuid` / `has no subject
  user` — the seat authorizes nothing yet.
- An INFO, `serve_ssh_agent: no installed ssh-signing record names a peer
  requester, so no peer can be served yet` — nothing peer-facing is live.

A later install repeats the WARN only for the authority that install ADDED or
CHANGED, so a sequence-only refresh is quiet by design; the full inventory is
the startup read.

*As run (gortyn/4.6, 2026-09-23 —
`results/transcripts/M4.6-{odin-dev,mac-dev}-preserve-review.txt`).* Read 2's
filter printed a JSON array with one object per record — `grant_id`,
`requesters`, `keys`, `kinds`, `human_in_loop`, `not_before_unix`,
`expires_at_unix` — three on odin-dev (the `control`, `counted` and `demo`
records, each naming mac-dev) and one on mac-dev (naming odin-dev); the
cross-check's last `grant.set_installed` row read `seq 5` on both. Read 3
found no door on either requester seat: odin-dev never sets one (its
container tier dials through the per-sandbox door), and mac-dev's was opened
only after odin-dev's review. After the restart the per-record WARNs matched
the list one for one, and the seat whose own door was configured (mac-dev)
also logged `the host agent door is OPEN`. Nothing in the log names the
`proxenos/agent/1` tenant as served; that is observed from the dialing seat's
first sign.

## 5. Rollback — four tiers

Escalating in cost. The first two need nothing but a config edit and a
restart; only tier 3 can change what is authorized.

| tier | action | cost | changes authorization? |
|---|---|---|---|
| 1 | `enforce = "audit"` | seconds | no |
| 2 | `enforce = "off"` | seconds | no |
| 3 | sign and deliver a corrected set at `seq + 1` | phone ceremony | **yes** |
| 4 | re-arm one exhausted budget in the ledger | local root | no |

**Tier 1 — back to advisory.** Everything serves again except SSH signing for
other machines, which needs a grant at every posture; the seat keeps recording
what it would have done. This is the right first move during an incident: it
restores service without discarding the evidence you need to fix the grant.

**Tier 2 — disarm.** The signing and egress verdicts are no longer computed;
ssh admission on a serving seat still evaluates and refuses (§0). With a real
upstream agent configured, `off` is the WIDEST signing posture — every
brokered sandbox can sign with every key the upstream holds — so a tier-2
disarm on such a seat ALSO unsets `ssh_agent_socket` in the same edit — and
unsetting it is NOT by itself a disarm: the door falls back to the daemon's
own `SSH_AUTH_SOCK`, and a service-managed daemon is handed one it never
asked for. *Observed on both seats at the gortyn/3.4 collection
(2026-09-15): before arming, mac-dev read `source="from SSH_AUTH_SOCK"` for
launchd's per-user agent (`/var/run/com.apple.launchd.*/Listeners`) and
odin-dev for the systemd user agent (`/run/user/1000/ssh-agent.socket`),
each probing ok. Both agents were empty and no sandbox was live, so nothing
was exposed — but an inherited agent holding keys is a door nobody opened.*
So: point `ssh_agent_socket` at a path that does not exist, so the door
answers `upstream_unavailable` whatever the service manager injects, and
CHECK it — the daemon's startup line names the resolved socket, its source
(configured / from `SSH_AUTH_SOCK` / unset) and whether it probe-connected.
Use this tier when the evidence is already captured and you want the
verdicts out of the picture.

**Tier 3 — a corrected set.** The only way to change a verdict. Sign at
`seq + 1` (the signer owns the sequence) and deliver (on one seat; the others
take it, ceremony runbook §6); install-iff-greater takes it and the diff is
recorded in the `grant.set_installed` row, including the ids the new set
revoked by omission. Note that revocation is BY OMISSION — a corrected set
must carry every grant you still want, not only the changed one.

**Tier 4 — the single-grant ledger re-arm.** For the specific case of a
counted grant whose budget was mis-sized (§2) and is now exhausted, where you
want the existing, correctly-scoped grant to keep working without a ceremony:

```sql
DELETE FROM grant_use_ledger WHERE grant_id = 'the-grant-id';
```

This resets the spent count for exactly one grant. It changes no
authorization: the grant's scope, subject, seat and window are all in the
signed record and are untouched. It is auditable but not preventable — the
local root can always do this, which ADR 0029 decision 9 records as the honest
floor of every host-resident control. Do it deliberately and narrowly; a
`DELETE` without the `WHERE` re-arms every budget on the seat.

Remove `[approval]` before rolling back below 0.29.0.

Before rolling proxd back below 0.32.0, put the newest signed grant set at
`[grants].set_path`: an older build does not read the seat's own copy and
starts on that file alone.
Take `serve_signed_state` out of `config.toml` first: an older build does not
start with a key that it does not know.

**Update (2026-12-29, #1172):** an older build does not read `join.toml`
either. A machine whose mesh is on by that file alone starts with the mesh off.
With `enforce` at `audit` or `on`, or with `ssh_agent_forward_seat` set, it
does not start. To keep the mesh on, first put what that file holds into
`config.toml`: its coordinator as a `[[mesh.coordinators]]` entry, its
entitlement address and suffixes under `[mesh.entitlement]`. If it holds
neither, a line `[mesh]` is enough.

## 6. What is NOT a rollback

**Deleting `grant-set.bin` does not disarm anything.** The installed set lives
in the daemon's memory for the life of the process, and an absent or
unreadable file is the not-yet-delivered steady state — the poller keeps the
set it has and keeps polling. So removing the file:

- changes nothing at all while the daemon is running, and
- from 0.32.0, changes nothing at the next restart either, unless its last save
  failed, which proxd's log says: the seat installs the same set again from its
  own copy, `<state_dir>/mesh/grant-set.kept.bin` (audit `source` `kept`).
  Before 0.32.0 that restart left an armed seat with no set.

To stop enforcing, change the posture (tier 1 or 2). To end every grant with
the root, sign a new set at a higher sequence with no records.

To end every grant on one seat without the root, take it out of the mesh: stop
proxd, remove the `[mesh]` table from `config.toml`, set `enforce = "off"`
(without a mesh proxd does not start at `audit` or `on`), and start it. No
other seat reaches it then. But at `off` its own requests are not checked
against any grant: read tier 2 (§5) about the agent socket first.

**Update (2026-12-29, #1172):** on a machine that has a `join.toml` beside its
`config.toml`, those steps are not enough: that file keeps the mesh on, and
other seats still reach this one. There, stop proxd and run `proxd leave`, which
removes `join.toml`, the root key and the member list. If it refuses, do what it
says before you start proxd. Then go on with the steps above, from the `[mesh]`
table. To come back, join again.

Removing the file at `[grants].set_path` and
`<state_dir>/mesh/grant-set.kept.bin` is not enough from 0.32.0: the seat takes
the set again from the next seat that is online. While it reaches none, an armed
seat has **no set** and denies every gated operation in every class
(`no_grant_set`). It also has no number to hold on to: the next set it finds, or
is given, installs at any sequence, an older one too.

**Rolling the set back to an earlier `seq` is refused**, by design: install
is strictly-greater-only, which is what makes revocation irreversible. A
refused candidate is recorded as `grant.set_rejected{rollback_refused}`. To
undo a grant change, sign a NEW set at a HIGHER sequence carrying what you
want.

## 7. Steady state — the aging band

Once armed, the seat watches its own set age and warns once, before it becomes
an outage.

A `grant.set_aging` row is appended when either deadline is more than half
spent: the set's age against its effective staleness ceiling, or **this seat's
own cert expiry** within half that ceiling. It fires once per installed set,
from the poller tick, and in **every posture including `off`** — an unarmed
seat's stale set has never denied anything, so nothing else would tell you.

Read `ceiling_source` on that row: `"signer"` means the authority's declared
refresh cadence is the binding half, `"local"` means your own
`max_set_staleness_secs` is. The two call for opposite fixes — re-run the
ceremony, or raise the seat's ceiling.

Past the ceiling, every new operation denies `grant_set_stale`. That row is
written **once per class per ceiling-length window**, and once per sandbox
within the class for a sandbox's request, not once per request, so a busy seat
does not bury the rest of the chain; the refusal itself still happens every
time. If you are seeing one such row per sandbox and a lot of refusals, that is
the suppression working as intended, not a partial outage.
