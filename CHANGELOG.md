# Changelog

Notable changes to Proxenos, newest first. The workspace follows SemVer and is
pre-`1.0`: a phase close bumps the minor, and patches carry fixes between
closes ([`docs/versioning.md`](docs/versioning.md)).

**Maintenance.** A user-visible change adds its entry under **Unreleased** in
the commit that makes it: what changed, and what an operator has to do about
it. The commit that bumps the workspace version moves those entries under a new
`## <version> — <date>` heading.

## Unreleased

### Fixed

- **`selfhost update --from latest` no longer trusts GitHub's run listing,
  which is intermittently stale.** On 2026-10-02 it offered a 09-28 build
  after two releases. A seat running a branch build compared `diverged` with
  that build, which the downgrade guard allows, so it would have installed it
  with no warning.
  - `latest` now reads main's HEAD and walks main's commits, taking the first
    whose **push run on main** has a successful `proxd-artifact-<os>` job. If
    HEAD has no green build for the platform it says why and names the build
    it used instead. The walk checks up to 40 commits with main CI push runs,
    capped at 100 total commit probes. An API error stops the install.
  - The attested bundle must be the commit `latest` resolved.
  - A `diverged` running build now installs with a warning instead of
    silently. The `behind` refusal is unchanged.
  - An older installed updater retains its old resolver until replaced.
    For the first anchored update, run `tools/selfhost/selfhost update
    --from latest` from a checkout containing this fix; a successful update
    from a bundle containing the fix refreshes `bin/selfhost` for subsequent
    invocations. The `branch:` lane still uses the run listing
    (`docs/future/0191`).

## 0.28.2 — 2026-10-02

### Added

- **Linux proxd bundles now carry the Firecracker guest image and VMM:
  bundle-installed seats offer the micro-VM tier.** Until now every Linux
  bundle embedded an empty placeholder, so a seat installed with `selfhost
  update --from …` came up with the tier ABSENT.
  - CI now builds the guest from the same commit and embeds it in every Linux
    bundle, the branch bundles, and the release AppImage's proxd.
  - The bundles and the AppImage also carry the pinned `firecracker` v1.16.2
    VMM beside proxd, without the jailer, along with its Apache-2.0 license
    texts. selfhost stages it beside the daemon.
  - proxd and `proxenos-doctor` look for the VMM in this order:
    `PROXENOS_FIRECRACKER_BINARY`, `firecracker_binary` in config.toml, the
    `firecracker` beside proxd, then `PATH`. A VMM you configured still wins.
  - `proxenos-doctor virtualization` now reads config.toml too. Pass
    `--state-dir` for a non-default state directory.
  - The self-hosted Firecracker tests boot the same guest and VMM, not copies
    kept on the runner.

  The only thing left for the seat to provide is read-write `/dev/kvm` for the
  daemon's user. The proxd log line `firecracker (micro-VM) tier OFFERED`
  confirms the tier is there. The Linux bundle grows from about 124 MB to
  241 MB, and the first start after each update unpacks about 540 MB
  into the state directory.
- **`sandbox attach` from the CLI no longer needs a capability.** Before, it
  required an `--exec-cap` minted in the same short-lived CLI session, which
  in practice meant hand-minting a user-bound exec capability. Now
  `proxenos-test-client sandbox attach <sandbox>` mints its own, the way the
  app's terminal pane does: scoped to exactly that sandbox's name and bound to
  the client's session, so it is revoked when the client exits. This adds no
  authority. The session already holds the owner's `CapabilityIssue`, and the
  daemon still checks ownership and the exec capability before the attach. The
  target can be a UUID, a unique UUID prefix (hex), the exact name, or the
  name the sandbox was launched under (`hermes-fn` finds
  `hermes-fn-8f314de0`); an ambiguous target lists the candidates, and the
  client prints `attaching to <id> (<name>)` to stderr first. The program
  defaults to `/bin/sh`. The capability is scoped by name, as the app's always
  has been; the client refuses to mint for a wildcard name (`*`, `**`,
  `…/**`, which no backend-named sandbox can carry today) and asks for
  `--exec-cap`, which only a user-bound capability can satisfy.
- **`sandbox attach --tmux[=SESSION]`** starts or rejoins a tmux session in
  the sandbox (default `main`), so closing your terminal detaches instead of
  ending the work. It works on the macOS, Linux container and Linux micro-VM
  tiers, whose guest images now ship `tmux` (and `ncurses-term`, for terminals
  beyond `ncurses-base` such as alacritty, wezterm, ghostty and kitty). The
  server socket goes in the tier's writable tmpfs: `/run` in the macOS guest;
  on Linux the client names the server `-L proxenos-<session>`, so tmux keeps
  the socket in its own `/tmp/tmux-<uid>/`, created 0700 and checked for
  owner and mode. A Windows sandbox has no tmux and refuses `--tmux` up
  front. The client runs `tmux -u` and sends `LANG=C.UTF-8` unless you set
  LANG, so non-ASCII text draws correctly. Inside tmux, closing the terminal
  no longer stops what runs there: Destroy the sandbox, or let its wall clock
  end it. Any process in the sandbox can drive the session, so a pane is not
  isolated from the agent. Copy-mode copies reach your clipboard only with
  `--raw-output`: tmux sends them to your terminal as OSC 52, which the
  output filter drops. The session name needs the `=`: write
  `--tmux=work`, because `--tmux work` reads `work` as the sandbox.
- **`sandbox attach` leaves your terminal as it found it.** Type `~.` at the
  start of a line to detach (`~~` sends a `~`). On every exit, including a
  SIGTERM, SIGINT, SIGHUP or SIGQUIT sent to the client, it resets the modes a
  full-screen program can leave on (alternate screen, mouse, bracketed paste,
  focus events, kitty keyboard flags, keypad and cursor modes, colors, the
  character set) before restoring the line discipline. It exits with the
  program's status (128+N for signal N), or 255 when the session ended
  without one, with the reason in the printed JSON. `--term` sets the guest's
  TERM; Ghostty's and kitty's `xterm-*` names are still sent as
  `xterm-256color` by default, since no Debian package carries them.

- **The app warns before a launch that would over-commit this computer's
  memory.** Before launching a recipe, the app adds the recipe's memory to
  what your running sandboxes were given. It compares the sum with the
  computer's memory less the reserve: the memory list's reserve, counted
  once. Over that, a warning gives the numbers and offers Launch anyway or
  Cancel. For example: "Launching hermes-fn (48 GB) would bring running
  sandboxes to 144 GB — over this Mac's 116 GB budget (128 GB − 12 GB
  reserve). 2 sandboxes are using 96 GB." A sandbox takes memory only as it
  uses it, so launching anyway can be fine. The check counts only your own
  sandboxes, and covers only launches from the app, not from the command
  line or strategos. It is skipped when the app cannot read the computer's
  memory. proxd itself does not check this yet
  ([future/0177](docs/future/0177-running-sandboxes-memory-is-never-checked-against-the-host.md)).

### Changed

- **Container-tier sandboxes can write `/tmp`.** The OCI spec always mounted
  a `/tmp` tmpfs, but the in-sandbox landlock ruleset left it under the
  read-only `/` rule, so nothing could create a file or socket there. It is
  now in the landlock write set, unless the recipe mounts anything at or
  under `/tmp`, and sized at half the sandbox's memory limit (it was
  unsized).
- **Firecracker (Linux micro-VM) sandboxes get a writable `/tmp`.** The
  backend mounts a tmpfs there, beside `/run/proxenos`, the twin of the
  container tier's `/tmp`: sized at half the guest's RAM (the kernel's default
  for an unsized tmpfs; allocated only as written) and in the guest's landlock
  write set. A recipe that mounts anything at or under `/tmp` keeps its own
  mounts and gets no `/tmp` tmpfs. Before, `/tmp` was part of the read-only
  root, so nothing could create a file or socket there. Every tmpfs the VM
  guests mount is now `nosuid,nodev`, as on the container tier.
- **`sandbox attach` works on Firecracker sandboxes.** The guest never had a
  devpts at `/dev/pts` (devtmpfs hid the image's mountpoint), and its
  `/dev/ptmx` was outside the in-guest landlock device grant, so every
  attach failed at `openpty`. The guest's init now makes `/dev/pts`, mounts
  devpts with the container tier's options (`nosuid,noexec,newinstance`), and
  points `/dev/ptmx` at `pts/ptmx`, as the container tier does; a failed step
  is reported on the guest console. In the attach, the TIOCSTI, TIOCCONS and
  TIOCLINUX ioctls fail with EPERM: an exec there is guest root with every
  capability, so one process could otherwise type into another's terminal or
  take over the console. Rebuild the Firecracker guest image
  (`assets/firecracker-guest/build.sh`) to pick it up.
- **`/dev/tty` works in an attach on both Linux tiers.** ssh, git and less
  open it to prompt (a passphrase, a password, a pager); the sandbox's
  landlock rules had silently left it out, so the open failed with
  "Permission denied". Rebuild the base and Firecracker guest images to pick
  it up.
- **A container sandbox's devpts is capped at 256 ptys**, so one sandbox can
  no longer take the host's whole shared pty pool.
- **`sandbox attach` filters the sandbox's output by default.** The client
  drops the escape sequences that make a terminal act on the host or read
  host files: clipboard access (OSC 52 and kitty's 5522), file transfer
  (iTerm2's OSC 1337, kitty's 5113), desktop notifications (OSC 9, 99, 777),
  every APC, PM and SOS string (kitty's graphics protocol among them), tmux's
  passthrough wrapper, iTerm2's tmux integration (every `p`-final DCS), kitty's
  DCS family (remote control included), and C1 controls whether raw 8-bit or
  UTF-8-encoded. It reads escapes the way a DEC/VT500 parser does, so a
  control character, DEL or stray byte inside an escape cannot smuggle one
  through, and it fails closed where parsers disagree. It also drops
  malformed UTF-8 (overlongs, stray bytes, cut-off sequences), so a terminal
  never decodes anything but well-formed text. A dropped sequence is replaced
  by ST (`ESC \`). Titles, hyperlinks, colors and the rest pass unchanged.
  Inline images need `--raw-output`, which turns the filter off. Details:
  `docs/architecture/harness-recipes.md` §"A terminal on a running sandbox".

- **The app's recipe editor offers more CPU and memory sizes, bounded by this
  computer.** The CPU list used to stop at 1, 2, 4, 8 and 16 cores, so a
  recipe could not ask for 12 cores on an 18-core Mac. It now offers 1 core,
  then every even count up to the number of CPUs the computer reports: 2, 4,
  6 … 18 on an 18-core Mac, and up to 10 on an 11-core one. The memory list
  adds 12, 24, 48 and 96 GB (and so on) between the powers of two: 1, 2, 4, 8,
  12, 16, 24, 32, 48, 64, 96, 128 … GB. On macOS and Linux it runs up to the
  computer's memory less a reserve for the computer itself: 4 GB on a
  computer with up to 32 GB, 8 GB up to 64 GB, and 12 GB above that. So it
  ends at 96 GB on a 128 GB Mac, 48 on 64, 24 on 32 and 12 on 16. Linux
  reports a little less than the installed memory, so a 16 GB Linux machine's
  list ends at 8. If the app cannot read the computer's memory, the list stops
  at 64 GB, as before. The reserve bounds one sandbox's size; the launch
  warning above weighs the sandboxes running at once. A recipe saved with a
  size that is not on a list (3 cores, 1.5 cores, or more than this computer
  has) still shows its own value. Nothing to do.

### Security

- **A sandbox's mount destinations can no longer widen its own confinement.**
  A guest mount path was copied verbatim into two strings that split on a
  separator: the guest's Landlock path lists, which split on `:`, and the VM
  tiers' kernel command line, which splits on whitespace. A tmpfs at `/x:/`
  therefore granted the sandbox Landlock write access to `/`. On a rootless
  Linux daemon that is the shared base image every later sandbox boots from,
  and a caller limited to sandboxes without writable host binds could still
  ask for it. A space in a path could add kernel command-line tokens, such as
  one that turns off the Firecracker guest's seccomp. So could a character
  such as `à`: the guest kernel splits its command line byte by byte, and
  counts byte 0xA0 (the second byte of `à`) as a space. These were found by
  code review. Sandbox create now refuses a guest mount path that holds a
  `:`, whitespace, a `"`, a control character or any non-ASCII character,
  that is not absolute or not in normal form (`/tmp/`, `/a/../b`), that is
  `/` itself, that lies at or under `/dev`, `/proc` or `/sys` (the kernel's
  own filesystems, which the sandbox's own plumbing reads), or that is
  longer than 4,095 bytes. The refusal is a `bad_request` that names the
  path and the rule, on every backend. A refusal for a forbidden character
  also names its code point, including `:` (`U+003A`). Recipe registration and launch refuse
  the same paths. On macOS, refusal happens before a sandbox identity or
  guest CID is allocated. Oversized non-UTF-8 paths also use an escaped
  prefix and byte length, keeping refusal output bounded. What to do:
  nothing, unless a recipe or script mounts at
  such a path. If one does, spell the path plainly in ASCII (`/tmp`, not
  `/tmp/`), and move any mount under `/dev`, `/proc` or `/sys` (a larger
  `/dev/shm`, say) elsewhere. A recipe stored earlier with such a path still
  lists, but will not launch until it is registered again with a plain path.

- **A literal env value can no longer forge a guest kernel parameter, or
  stop a VM from booting.** On the VM tiers (Firecracker, macOS, Windows)
  each literal env entry rides the guest's kernel command line. Values with
  whitespace or control characters were already refused, but the guest
  kernel reads the line byte by byte, and treats byte 0xA0 as a space and
  `"` as a quote. A value holding `à` (whose second byte is 0xA0) could add
  a kernel parameter such as `lsm=…`; a value holding `"` merged every
  token after it, and the VM did not boot. Sandbox create now refuses, on
  the VM tiers, a literal value holding a `"` or any character whose UTF-8
  holds byte 0xA0. Other non-ASCII text (`José`, `日本語`) is still
  accepted on macOS and Windows. On Firecracker, whose command-line loader
  takes only printable ASCII, a non-ASCII literal is now refused at create
  instead of failing at the VMM. Each refusal is a `bad_request` naming the
  entry, never the value. The container tier is unaffected. What to do: nothing, unless a
  recipe's `extra_env` or a script's env carries such a value; pass it
  through a file or a credential instead.

## 0.28.1 — 2026-10-01

### Fixed

- **A seat no longer leaves a mesh connection open for every fleet inference
  request.** Each request for a model on another seat dials its own mesh
  connection, and until now neither seat ever closed it. iroh's keepalive held
  each one open, so they piled up on both seats until proxd restarted. After
  ~450 requests, an otherwise idle mac-dev proxd ran at 12.5–110.7 % CPU and
  ~100 MB more memory; a restart brought it back to under 1 %. The requesting
  seat now closes the connection when the request ends: finished, refused, cut
  short, or abandoned by the client. The serving seat also closes a connection
  its requester leaves idle for 30 s, so an updated serving seat cleans up
  after a requesting seat still on 0.28.0. Nothing to do: the update's restart
  frees the connections a seat already holds.

## 0.28.0 — 2026-09-28

### Added

- **A sandbox can SSH to a fleet seat its recipe declares.** A sandbox
  launched from a recipe declaring `<uuid>.mesh` (on a seat armed `on`) can
  now run `ssh user@<uuid>.mesh`. proxd's egress proxy hands the connection to
  the same mesh dialer the host's `ssh <uuid>.mesh` uses, never to DNS, and
  checks the seat's host key against the host's pin store. The sandbox never
  pins a seat: dial it once from the host first. The target admits the
  sandbox as the dialing seat, under that seat's `ssh-admission` grant, and
  the brokered agent signs only under an `ssh-signing` grant for the
  destination. A sandbox holds at most 4 such connections at once. A refusal
  before proxd contacts the seat is a `403` whose `network.connection_denied`
  reason says why: `destination_not_in_policy` (not declared),
  `mesh_seat_unpinned`, `mesh_self_target`, `mesh_stream_limit`,
  `mesh_unavailable` (no mesh on this seat), `internal` (the pin store could
  not be read), or a capability reason. Once proxd has dialed, a failed dial, a pin removed in
  the meantime, or a host key that no longer matches the pin (a rotated seat
  key, say) answers `502` and closes with no data; proxd writes no pin. For a
  rotated key: remove the pin on the host (`ssh-keygen -R <uuid>.mesh -f
  <state_dir>/ssh/host-pins`), dial the seat once from the host, then
  relaunch the sandbox. How to declare a seat, log in, run `remote-gate` from
  the sandbox and use a host alias (`~/.ssh/config` in the sandbox is not
  read; use `ssh -F`): `docs/architecture/harness-recipes.md` §"Declaring a
  fleet seat".
- **proxd says why a sandbox lost its egress, once per capability.** A
  sandbox's network capabilities are bound to the session that launched it,
  so when that session closes, every connection the sandbox then makes is
  refused `capability_revoked` — silently, apart from the audit rows. proxd
  now logs one WARN per revoked capability (the `NetworkPolicy`, and the
  `SshDial` for its declared fleet seats), naming the capability, what its
  loss refuses and the recorded revoke reason, with the remedy if the
  launching session closed: relaunch it from a session that stays open
  ([future/0073](docs/future/0073-session-bound-network-policy-outlives-nothing.md)).

### Changed

- **A `.mesh` destination must name exactly one fleet seat.** The `.mesh`
  suffix is reserved for fleet seats (gortyn/phase-5). A recipe or a
  `NetworkPolicy` capability may declare one only as `<uuid>.mesh` (the
  seat's device uuid, hyphenated), over `ssh`, on port 22. `recipe register
  --ssh`, the app, `IssueCapability` and attenuation refuse anything else:
  `*.mesh`, a name such as `odin-dev.mesh`, the 32-hex uuid form, another port
  or protocol. A recipe stored before this rule still lists but cannot launch,
  and the app will not edit or toggle it in place: remove it and register a
  corrected one.
- **A recipe declaring a fleet seat launches only on a seat armed `on`.** A
  recipe with a `<uuid>.mesh` destination registers at any grant posture, but
  `recipe launch` refuses it (`bad_request`, naming the posture and the arming
  runbook) unless this seat's `[grants] enforce` is `on`. At `on` the launch
  pre-issues an `SshDial` capability for exactly the declared seats. Such a
  destination is recipe-only: a raw `SandboxCreate` carrying one is refused.
- **A sandbox trusts a declared fleet seat's host key only from the host's pin
  store.** For a `<uuid>.mesh` destination, the sandbox's derived
  `known_hosts` carries exactly the keys the host pinned for that seat. Your
  own `known_hosts` lines can still revoke a key for it, but no line of yours,
  wildcard or `@cert-authority` included, vouches for it. Your lines for other
  destinations keep working exactly as before. A seat the host has not pinned
  gets a proxd WARN at launch: dial it once from the host (`ssh <uuid>.mesh`),
  then relaunch. The launch-time WARN that nothing in your known_hosts vouches
  for a destination now names only ordinary destinations declared `ssh` or
  `tcp`, never a seat or an HTTPS-only host. It still checks the file as a
  whole: a line for an HTTPS-only host suppresses it even when a declared ssh
  host has none (an ssh client that keeps the injected
  `StrictHostKeyChecking yes` still refuses that host).
- **A recipe launch whose sandbox create fails revokes what it pre-issued.**
  `recipe launch` mints a sandbox's capabilities before it asks the backend to
  create the sandbox. When the create fails, those capabilities are now
  revoked before the error returns (they used to wait for the session to
  close). A backend can fail after the sandbox has started (after a transient
  audit-store fault, say), and the sandbox would otherwise keep a working
  network policy and fleet-seat dial capability
  ([future/0155](docs/future/0155-a-create-that-fails-after-registration-leaves-a-running-sandbox.md)
  records the rest).
- **A sandbox's signing verdicts name the sandbox in the audit log.** When a
  sandbox signs through its brokered SSH agent, the `grant.allowed` and
  `grant.denied` rows now carry that sandbox in `actor_sandbox`; before, they
  joined to it only by sitting next to its `agent.request` row. The same
  column is set on the dialer's `ssh.stream_closed` row for a stream a sandbox
  opens to a fleet seat. The inference endpoint's egress-grant rows still name
  no sandbox ([future/0150](docs/future/0150-grant-denied-rows-carry-no-actor-sandbox.md)).
  Nothing to do.
- **An `ssh-admission` grant now also admits that seat's sandboxes.** A
  target seat cannot tell a sandbox's connection from the dialing seat's own:
  both arrive as the dialing seat. So on a dialing seat armed `on`, every
  installed `ssh-admission` grant for it also admits the sandboxes there whose
  recipes declare the target. The gortyn/5 ceremony re-presented the four
  affected grants under new ids that say so (`…-incl-sandboxes-3`). What a
  sandbox may sign is still decided by the dialing seat's `ssh-signing`
  grants.
- **Dialing your own seat over fleet SSH is refused as a mistake.**
  `ssh <this seat's uuid>.mesh` on the host used to answer `unavailable`,
  because the mesh cannot connect a seat to itself; it now answers
  `bad_request` ("a seat never dials itself") before anything is dialed. A
  sandbox's CONNECT to its own seat is refused `mesh_self_target`.

## 0.27.2 — 2026-09-28

### Added

- **proxd logs `host_resumed` when its host was asleep.** A seat on a laptop
  drops off the mesh while the machine sleeps, and each wake logs a burst of
  relay and peer resets that read like a relay fault. proxd now logs
  `INFO mesh: host_resumed slept_secs=… resumed_at=…` at the wake, just before
  that burst, on macOS and Linux (Windows is likely blind:
  [future/0154](docs/future/0154-host-resume-detector-is-likely-blind-on-windows.md)).
  Nothing to do.
- **The Fleet pane shows when this seat's host last woke.** A new "Host last
  woke" row reads, for example, "3m ago (asleep 9h)", so peers all going
  `gone` at once can be matched to the Mac having slept. It rides a new
  mesh-status field (tag 98, field 11), which `proxenos-test-client fleet
  status` also prints.

### Changed

- **A model served only by an unreachable mesh peer is a `503`, not a `404`.**
  When every pool for the requested model sits on a peer that is asleep or
  offline, the inference endpoint answers `503` naming the peer (for example
  "model `qwen` is served only by mesh peer odin (c41d6486), unreachable right
  now"). The old `404 no eligible pool for this model` read as a pool-config
  fault, and clients never retry a 404; they do retry a 503. The remaining
  `404`'s count now covers only pools for the requested model. Nothing to do.
- **Dependencies: iroh 1.0.1 → 1.2.0, vendored with one patch.** The mesh
  transport now builds from `third_party/iroh`, which is iroh 1.2.0 from
  crates.io plus the one-line fix below, pinned to exactly `=1.2.0`
  ([invariants.md](docs/architecture/invariants.md), the iroh pin bullet).
  The lock also moves `noq` to 1.3.0 and drops `hickory-resolver` for
  `n0-dns-resolver`. Nothing to do.

### Fixed

- **A mesh seat no longer floods the network and runs out of memory after
  losing its relay.** When a seat that dials peers lost its relay (a relay
  outage, or the seat's own network dropping), iroh could start re-queueing
  the same path-open on every retry. proxd then used several cores, sent tens
  of thousands of tiny UDP packets a second at one peer, grew to tens of GB,
  and every new connection to that peer timed out (`fleet-view pull failed …
  dial timed out`). Until now the only cure was restarting proxd. The vendored
  iroh queues each such path-open once
  ([`future/0121`](docs/future/0121-iroh-upstream-path-open-spin-and-relay-token-refresh.md)
  part A). Nothing to do.

## 0.27.1 — 2026-09-24

### Added

- **The `hermes` harness recipe.** `recipe register --harness hermes` builds a
  brokered [Hermes Agent](https://github.com/NousResearch/hermes-agent) recipe:
  keyless, OpenAI-compatible, on the VM floor. It can be registered but is not
  seeded. The setup installs the pinned release (`v2026.9.21`) into the harness
  folder once, then points Hermes at the broker on every launch. Register it
  with `--model` naming a tool-calling model whose context window is at least
  131,072 tokens. See
  [`harness-recipes.md`](docs/architecture/harness-recipes.md) §Hermes.

### Changed

- **Breaking (CLI):** `recipe register --tier separate-kernel` is now
  `--tier virtualized`, with no alias; the old value is refused. Recipes
  already registered are unaffected, because they store the tier, not the
  word. The wire and code identifiers (`ISOLATION_TIER_SEPARATE_KERNEL`,
  `IsolationTier::SeparateKernel`) are unchanged.
- **`recipe register --interactive --tier virtualized` is accepted.** The
  Claude Code subscription runbook now covers the VM tier (operator decision,
  2026-09-24), so the interactive-broker variant can request the VM floor; it
  still defaults to the container tier. The runbook itself is rewritten: log
  in with `/login` inside the guest (on macOS the host's login is in the
  Keychain and cannot be mounted), use the OpenAI flavor so Claude Code keeps
  its own inference on the subscription, and allow `api.anthropic.com`,
  `claude.ai` and `platform.claude.com`. See
  [`harness-recipes.md`](docs/architecture/harness-recipes.md)
  §`claude-code-subscription`.

### Fixed

- **Security: the seeded recipes no longer allow `*.github.com`.** The
  `claude-code`, `pi` and `opencode` seeds' egress was `registry.npmjs.org`,
  `github.com` and `*.github.com`. Egress checks host and port, not the
  protocol inside the tunnel, so the glob also allowed `ssh.github.com:443`,
  GitHub's SSH endpoint on port 443. A sandbox launched with
  `--agent-brokering` from one of these recipes could therefore sign in to
  GitHub with a key a seat grant authorizes for GitHub, without the recipe
  declaring `github.com:22`. The seeds now allow `registry.npmjs.org` and
  `github.com` only (their installs use nothing else), and existing installs
  flip their unmodified seeded rows on the next daemon start.
  **What to do:** a recipe you registered from the `claude-code` base
  (`recipe register`, including `--interactive`) before this release keeps
  `*.github.com`; if it matters to you (above all if it has
  `--agent-brokering`), `recipe remove` it and register it again. A seeded
  recipe you edited is left alone, and the daemon logs a warning naming it.
  ([`future/0148`](docs/future/0148-the-brokered-bases-github-glob-admits-github-ssh-on-443.md))
- **A sandbox that would boot without its mounts is now refused.** On the VM
  tiers each recipe `extra_env` entry rides the guest kernel's command line,
  and the kernel keeps only 2,047 bytes of it, dropping the rest from the end,
  where the mount tokens are. A longer line used to boot without its
  workspace or harness folder and report nothing (on Linux's micro-VM tier,
  where Firecracker adds 95 bytes of its own, it failed to start with an
  unclear error instead). Launching one now fails with `bad_request`, naming
  the line's length and `extra_env` as the thing to shorten. Every recipe
  Proxenos builds fits with at least 500 bytes to spare.
  ([`future/0144`](docs/future/0144-a-guest-kernel-command-line-past-2048-bytes-loses-its-mount-tokens.md))
- [`tools/offload/README.md`](tools/offload/README.md) no longer says a
  brokered recipe injects `PROXENOS_ENDPOINT`; nothing does. To run `offload`
  inside a sandbox, set `PROXENOS_ENDPOINT=http://127.0.0.1:52002` in the
  recipe's `extra_env`.
- **App:** the Recipes pane labels a VM-floor recipe `virtualized`, the CLI's
  word, instead of `micro-VM`, which was wrong on macOS and Windows; off Linux
  a container-tier recipe is labelled `virtualized` too, because it runs the
  same VM there. The Grants pane now names ssh signing among the live
  enforcement points; it listed only inference egress and ssh admission.

## Earlier versions (0.0.1 – 0.27.0)

These rows were reconstructed when this file was started (2026-09-24) from the
phase ↔ version table in [`docs/versioning.md`](docs/versioning.md), which stays
the authority for what each version marks, and from the merge that bumped the
workspace version on `main`. There are no release tags yet, so a row's date is
the day its version landed on `main`. Each close text lives in the linked PRD
or phase summary.

| Version | Landed on `main` | What it marks | Details |
|---|---|---|---|
| `0.27.0` | 2026-09-23 ([#337](https://github.com/proxenos-systems/proxenos/pull/337)) | gortyn/phase-4 close: mesh agent forwarding | [PRD](docs/prds/gortyn/phase-4-mesh-agent-forwarding.md) |
| `0.26.0` | 2026-09-15 ([#316](https://github.com/proxenos-systems/proxenos/pull/316)) | gortyn/phase-3 close: sandbox ssh-agent brokering | [PRD](docs/prds/gortyn/phase-3-ssh-agent-brokering.md) |
| `0.25.0` | 2026-09-02 ([#294](https://github.com/proxenos-systems/proxenos/pull/294)) | gortyn/phase-2 close: the SSH stream bridge; loopback-only seats behind the mesh | [PRD](docs/prds/gortyn/phase-2-ssh-stream-bridge.md) |
| `0.24.1` | 2026-08-20 ([#235](https://github.com/proxenos-systems/proxenos/pull/235)) | patch: the repo-correctness hardening batch | [PRD](docs/prds/repo-correctness-hardening.md) |
| `0.24.0` | 2026-08-18 ([#226](https://github.com/proxenos-systems/proxenos/pull/226)) | gortyn/phase-1 close: the factor-signed grant plane, ceremony v5 on the phone | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.23.0` | 2026-08-18 ([#225](https://github.com/proxenos-systems/proxenos/pull/225)) | gortyn/phase-1 spike close: ADR 0029 ratified by execution | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.22.0` | 2026-08-07 ([#168](https://github.com/proxenos-systems/proxenos/pull/168)) | byzantion/phase-10 close: billing & subscription | [PRD](docs/prds/byzantion/phase-10-billing-and-subscription.md) |
| `0.21.0` | 2026-07-22 ([#155](https://github.com/proxenos-systems/proxenos/pull/155)) | byzantion/phase-9 close: writable workspace on all four backends | [PRD](docs/prds/byzantion/phase-9-writable-workspace.md) |
| `0.20.0` | 2026-07-17 ([#72](https://github.com/proxenos-systems/proxenos/pull/72)) | byzantion/phase-8 close: the Firecracker micro-VM tier | [PRD](docs/prds/byzantion/phase-8-firecracker-microvm.md) |
| `0.19.1` | 2026-07-16 ([#70](https://github.com/proxenos-systems/proxenos/pull/70)) | patch: the vLLM backend | [PRD](docs/prds/byzantion/vllm-backend.md) |
| `0.19.0` | 2026-07-16 ([#69](https://github.com/proxenos-systems/proxenos/pull/69)) | byzantion/phase-7 close: the Windows seat | [PRD](docs/prds/byzantion/phase-7-windows-seat.md) |
| `0.18.1` | 2026-07-13 ([#66](https://github.com/proxenos-systems/proxenos/pull/66)) | patch: the adversarial-review fix batch | [versioning.md](docs/versioning.md) |
| `0.18.0` | 2026-07-12 ([#65](https://github.com/proxenos-systems/proxenos/pull/65)) | byzantion/phase-6 close: fleet UI and relay selection | [PRD](docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md) |
| `0.17.0` | 2026-07-10 ([#64](https://github.com/proxenos-systems/proxenos/pull/64)) | byzantion/phase-5 close: fleet discovery and the embedded coordinator | [PRD](docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md) |
| `0.16.1` | 2026-07-09 ([#63](https://github.com/proxenos-systems/proxenos/pull/63)) | patch: copyright holder is Proxenos Systems PBC | [versioning.md](docs/versioning.md) |
| `0.16.0` | 2026-07-09 ([#62](https://github.com/proxenos-systems/proxenos/pull/62)) | byzantion/phase-4 close: fleet-aware routing | [PRD](docs/prds/byzantion/phase-4-fleet-aware-routing.md) |
| `0.15.0` | 2026-07-06 ([#61](https://github.com/proxenos-systems/proxenos/pull/61)) | byzantion/phase-3 close: cross-machine identity and audit | [PRD](docs/prds/byzantion/phase-3-cross-machine-identity.md) |
| `0.14.0` | 2026-07-05 ([#57](https://github.com/proxenos-systems/proxenos/pull/57)) | byzantion/phase-2 close: fleet coordination | [PRD](docs/prds/byzantion/phase-2-fleet-coordination.md) |
| `0.13.0` | 2026-07-04 ([#52](https://github.com/proxenos-systems/proxenos/pull/52)) | byzantion/phase-1 close: mesh transport | [PRD](docs/prds/byzantion/phase-1-mesh-transport.md) |
| `0.12.1` | 2026-06-30 (`15a64037`) | patch: post-phase-12 docs de-risk (`future/0031` Path B) | [versioning.md](docs/versioning.md) |
| `0.12.0` | 2026-06-30 ([#46](https://github.com/proxenos-systems/proxenos/pull/46)) | v1.0/phase-12 close: the Windows-native HCS sandbox | [PRD](docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md) |
| `0.11.0` | 2026-06-27 ([#43](https://github.com/proxenos-systems/proxenos/pull/43)) | v1.0/phase-11 close: the Pi and OpenCode harnesses | [PRD](docs/prds/v1.0/phase-11-additional-harnesses.md) |
| `0.10.8` | 2026-06-23 ([#42](https://github.com/proxenos-systems/proxenos/pull/42)) | patch: pre-1.0 release readiness (the defer-`1.0.0` decision) | [PRD](docs/prds/v1.0/pre-1.0-release-readiness.md) |
| `0.10.1`–`0.10.7` | 2026-06-23 ([#41](https://github.com/proxenos-systems/proxenos/pull/41)) | v1.0/phase-10: the Linux app and AppImage (per-milestone patches), then Linux-app polish, the sandbox-capable selfhost and the PR #41 remediation | [PRD](docs/prds/v1.0/phase-10-linux-app.md), [10.5](docs/prds/v1.0/10.5-linux-app-polish.md) |
| `0.9.0` | 2026-06-20 ([#40](https://github.com/proxenos-systems/proxenos/pull/40)) | v1.0/phase-9 close: the LM Studio backend | [PRD](docs/prds/v1.0/phase-9-lmstudio-backend.md) |
| `0.8.2` | 2026-06-15 ([#30](https://github.com/proxenos-systems/proxenos/pull/30)) | patch: CI/CD housekeeping | [versioning.md](docs/versioning.md) |
| `0.8.1` | 2026-06-14 ([#29](https://github.com/proxenos-systems/proxenos/pull/29)) | patch: the 8r cleanup | [PRD](docs/prds/v1.0/8r-cleanup-milestone.md) |
| `0.8.0` | 2026-06-14 ([#28](https://github.com/proxenos-systems/proxenos/pull/28)) | v1.0/phase-8 close: the control-plane app and distribution; v1.0 feature-complete | [PRD](docs/prds/v1.0/phase-8-control-plane.md) |
| `0.7.0` | 2026-06-12 ([#27](https://github.com/proxenos-systems/proxenos/pull/27)) | v1.0/phase-7 close: the unified inference endpoint | [PRD](docs/prds/v1.0/phase-7-endpoint.md) |
| `0.6.0` | 2026-06-11 ([#26](https://github.com/proxenos-systems/proxenos/pull/26)) | v1.0/phase-6 close: the routing engine | [PRD](docs/prds/v1.0/phase-6-routing.md) |
| `0.5.0` | 2026-06-10 ([#25](https://github.com/proxenos-systems/proxenos/pull/25)) | v1.0/phase-5 close: hosted adapters | [PRD](docs/prds/v1.0/phase-5-hosted-adapters.md) |
| `0.4.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24)) | v1.0/phase-4 close: harness recipes | [PRD](docs/prds/v1.0/phase-4-harness-recipes.md) |
| `0.3.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24), with `0.4.0`) | v1.0/phase-3 close: network policy, stamped at v1.0/4.5 | [PRD](docs/prds/v1.0/phase-3-network-policy.md) |
| `0.2.0` | 2026-06-08 ([#23](https://github.com/proxenos-systems/proxenos/pull/23)) | v1.0/phase-2 close: the oMLX adapter | [PRD](docs/prds/v1.0/phase-2-omlx-adapter.md) |
| `0.1.0` | 2026-06-07 ([#22](https://github.com/proxenos-systems/proxenos/pull/22)) | v1.0/phase-1 close: the pool registry | [PRD](docs/prds/v1.0/phase-1-pool-registry.md) |
| `0.0.4` | 2026-06-04 (`64608562`) | doc census and housekeeping | [versioning.md](docs/versioning.md) |
| `0.0.3` | 2026-05-21 (`91ea8360`) | the foundation → v1.0 boundary | [versioning.md](docs/versioning.md) |
| `0.0.2` | 2026-05-05 (`f3246861`) | foundation/phase-3 close: the credential broker | [summary](docs/foundation/phase-3-summary.md) |
| `0.0.1` | 2026-04-21 (`e322d383`, the workspace skeleton) | foundation/phases 1–2: identity and the capability system | [1](docs/foundation/phase-1-summary.md), [2](docs/foundation/phase-2-summary.md) |
