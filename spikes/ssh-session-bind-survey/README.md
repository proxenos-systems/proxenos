# ssh session-bind survey

A measurement, not a design. **How often does a real SSH client tell the agent
where a signature is going?** The answer sets how much destination granularity
[gortyn/phase-3](../../docs/prds/gortyn/phase-3-ssh-agent-brokering.md)'s
`ssh-signing` grant binding can actually demand — its threat model says
granularity "degrades to user + service" for older clients, and this survey
replaces that estimate with numbers.

Unlike `spikes/iroh-mesh` and `spikes/context-delta`, this spike has no
executable spec under `docs/spikes/` and no graduating artifact: it produces
evidence, and the evidence's durable home is the dated note in the phase-3 PRD.
Everything here is throwaway.

## Quarantine

Scripts only — nothing Rust, no `Cargo.toml`, so the root workspace, the
acceptance gate, and `cargo deny` never see it, and the CI license sweep (which
walks `crates`, `app/src-tauri`, `ios`, `spikes` for `.rs`) finds nothing here
to check. The rig builds its own world: a
dedicated `ssh-agent` holding a freshly generated key, and an unprivileged
loopback `sshd` that accepts it. **The operator's real agent, real keys, and
real hosts are never involved** — the survey measures client behaviour, which
is independent of whose key signs.

## What's here

| Piece | Role |
|---|---|
| `agent-tap.ts` | the logging ssh-agent passthrough — forwards every byte verbatim, parses a copy, emits one JSONL record per message |
| `summarize.ts` | `results/session-bind.jsonl` → the answer table (`results/SUMMARY.md`) |
| `scripts/rig.sh` | the throwaway world: agent + key + unprivileged loopback sshd |
| `scripts/leg.sh` | run one leg with the tap spliced in |
| `scripts/run-legs.sh` | the native legs: ssh, scp, sftp, rsync, git push/clone, git SSHSIG |
| `scripts/leg-old-client.sh` + `scripts/old-client/` | the pre-8.9 leg — OpenSSH 8.4p1 built from source in a container |
| `scripts/check_evidence.sh` | hygiene: every line parses, no NULs, no key or signature material |
| `results/` | append-only JSONL + the generated summary |
| `record-frames.ts` + `scripts/record-vectors.sh` | **not survey evidence** — the gortyn/3.1 golden-frame recorder (see below) |

## Recording golden frames for the crate (gortyn/3.1)

`record-frames.ts` is a second verbatim passthrough that RECORDS every frame
it forwards — chained `client → record-frames.ts → agent-tap.ts → agent` —
as the golden vectors of `crates/proxenos-ssh-agent-broker/tests/vectors/`.
It writes outside `results/` (the tap's no-payload contract and
`check_evidence.sh` keep guarding the survey's evidence), redacts the bodies
of the request types that can carry a private key, a PIN or a passphrase
(17/20/22/23/25/26), and records whole frames base64 so the crate's decoder
consumes exactly the wire bytes. `scripts/record-vectors.sh` brings its own
world — `rig.sh` stays as the survey measured with — with FIVE host-key types
(ed25519, ecdsa 256/384/521, rsa) in a short `mktemp -d /tmp/…` directory
(unix socket paths are capped at 104 bytes on macOS; a worktree path runs
past it), and runs the legs one connection each: `ssh` per host-key type,
`git push`, `git commit -S`, a two-hop `ssh -A` (the forwarded channel's
first frame is a session-bind with `is_forwarding = 1`), and the 8.4p1
container. The tap's parsed record for the same run lands beside each
frames file as the independent expected values.

## Run it

```sh
scripts/rig.sh start
scripts/run-legs.sh          # native client legs
scripts/leg-old-client.sh    # pre-8.9 leg (needs a Docker daemon)
scripts/check_evidence.sh
bun summarize.ts > results/SUMMARY.md
scripts/rig.sh stop
```

## What it found

Full table: [`results/SUMMARY.md`](results/SUMMARY.md). The four findings that
matter to phase-3:

1. **Modern clients bind on two independent channels, not one.** Every
   transport signature from OpenSSH 10.3p1 — `ssh`, `scp`, `sftp`, `rsync`,
   `git push`, `git clone` — carried *both* a `session-bind@openssh.com`
   extension *and* the `publickey-hostbound-v00@openssh.com` userauth method,
   and the two named the same host key every time (zero disagreements).
2. **The hostbound method is the stronger channel**, and the survey's main
   correction to the PRD's framing. OpenSSH 8.9 added it alongside
   session-bind; it carries the **server host key inside the to-be-signed
   blob**, so a broker that parses the TBS — which phase-3 locked decision 3
   requires anyway — learns the destination without trusting a separate
   extension message, and without any per-connection state. Note the parser
   consequence: a validator that accepts only the classic `publickey` method
   would **reject every signature a current OpenSSH client makes**.
3. **Pre-8.9 degrades exactly as the threat model assumed, and no worse.**
   OpenSSH 8.4p1 sent plain `publickey` with no extension and no host key:
   user + service only, 0% destination-bound. The degradation is a clean
   binary — a client either has both channels or neither.
4. **SSHSIG has no destination to bind to, on any client version.** Git commit
   signing never opens a session, so `git`-namespace signatures carry no host
   context at all. Host-shaped binding is structurally inapplicable there; the
   namespace is the only handle, which is what the PRD's SSHSIG allow-list
   already assumes.

Incidental, but load-bearing for the eventual `proxenos-ssh enable` flow: a
global `IdentityAgent` in `~/.ssh/config` **silently overrides
`$SSH_AUTH_SOCK`**. The first survey run recorded zero connections because the
operator's config pointed every client at a different agent. Any host-side
agent-brokering flow that assumes the environment variable is sufficient will
be bypassed the same way, with no error.

## Honest limits

- **One client family.** OpenSSH 10.3p1 and 8.4p1 are the endpoints of the
  range; nothing here measures PuTTY/Pageant, libssh2, or Go's `x/crypto/ssh`
  — each has its own agent behaviour, and none was exercised.
- **VS Code Remote-SSH was not run** — it is not installed on the survey host.
  It drives the system `ssh` binary rather than speaking the agent protocol
  itself, so its row would be the `ssh` row of whatever client version the host
  ships; that reasoning is *not* a measurement, and the leg stays unrun.
- **One signature per leg.** The legs are single connections, so the
  percentages are categorical (does this client bind at all?), not frequencies
  over sustained real use.
- The pre-8.9 client is built `--without-openssl`, restricting it to ed25519 +
  chacha20-poly1305. That is a crypto-selection difference only; the userauth
  method and extension behaviour under test are unaffected.
