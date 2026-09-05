# Golden frames (gortyn/3.1)

Real ssh-agent protocol traffic from real OpenSSH clients against the
session-bind survey's rig shape — a throwaway agent holding a freshly
generated ed25519 key and an unprivileged loopback sshd with five host-key
types — recorded 2026-09-05 by
[`spikes/ssh-session-bind-survey/scripts/record-vectors.sh`](../../../../spikes/ssh-session-bind-survey/scripts/record-vectors.sh).
Every key here is throwaway public material: the private halves lived in a
`mktemp -d` runtime directory that the recorder removed when it exited. The
user key is `SHA256:fjUxSWFMDpm2s2YfyyXwvLqFKOuvpGuvAaaciRDDFLE` in every leg.

Two files per leg, both JSONL, both from the same run:

- `<leg>.frames.jsonl` — every frame, whole (length word, type byte,
  contents — exactly what `FrameDecoder` consumes), base64 in `b64`, with
  `conn`/`seq`/`dir` (`c2a` client→agent, `a2c` agent→client) and `type`.
  The first line is a header (`recorded`, `ssh`, the host-key algorithm and
  fingerprint, the user-key fingerprint, the redacted type set); `connect` /
  `disconnect` / `stop` lines delimit connections. Written by
  `record-frames.ts`, a verbatim passthrough that never writes the bodies
  of types 17/20/22/23/25/26 — the loader asserts none is present.
- `<leg>.tap.jsonl` — the survey's own `agent-tap.ts` (chained behind the
  recorder) parsing the same run: fingerprints, users, methods, session-id
  digests, `is_forwarding`. A second implementation in another language of
  the same grammars, so the `vectors` test's expected values were never
  derived from the crate under test. The key fingerprints in the headers
  come from a third: `ssh-keygen -lf`.

| Leg | Client | Host key | Host-key fingerprint | Frames per connection (type bytes) |
|---|---|---|---|---|
| `git-push` | OpenSSH_10.3p1 | `ssh-ed25519` | `SHA256:vvZv5xljE6cqcgo7wIXFMMOn6qQLBkt1B+TmkvXYs+I` | →27 ←6 →11 ←12 →13 ←14 |
| `git-sshsig` | OpenSSH_10.3p1 | `—` | `—` | →11 ←12 →13 ←14 |
| `old-client-8.4p1` | OpenSSH_8.4p1-container | `—` | `—` | →11 ←12 →13 ←14; →11 ←12 →13 ←14 |
| `ssh-A-forwarded` | OpenSSH_10.3p1 | `ssh-ed25519` | `SHA256:vvZv5xljE6cqcgo7wIXFMMOn6qQLBkt1B+TmkvXYs+I` | →27 ←6 →11 ←12 →13 ←14; →27 ←6 →27 ←6 →11 ←12 →13 ←14 |
| `ssh-ecdsa-p256` | OpenSSH_10.3p1 | `ecdsa-sha2-nistp256` | `SHA256:jF2jKriGIXKfpMyxrmgzIljAY3Gk4kNEIPKTIK3sL58` | →27 ←6 →11 ←12 →13 ←14 |
| `ssh-ecdsa-p384` | OpenSSH_10.3p1 | `ecdsa-sha2-nistp384` | `SHA256:wCUNCG4HEFe0zmR4DliOmJP4cNgKzJeL7IkyEbcOB2Q` | →27 ←6 →11 ←12 →13 ←14 |
| `ssh-ecdsa-p521` | OpenSSH_10.3p1 | `ecdsa-sha2-nistp521` | `SHA256:q+Oh3wxsnnxDh0sh1AP/cNNvgo+rHnX3LCXXmiLPUYI` | →27 ←6 →11 ←12 →13 ←14 |
| `ssh-ed25519` | OpenSSH_10.3p1 | `ssh-ed25519` | `SHA256:vvZv5xljE6cqcgo7wIXFMMOn6qQLBkt1B+TmkvXYs+I` | →27 ←6 →11 ←12 →13 ←14 |
| `ssh-rsa-sha2-512` | OpenSSH_10.3p1 | `rsa-sha2-512` | `SHA256:bKdSHxQjcFzoVNP6KHqkZulYn3d7Akc/CzFarPXW+Qo` | →27 ←6 →11 ←12 →13 ←14 |

What each pins: the five `ssh-*` legs are one connection each — a verified
`session-bind@openssh.com` (→27, ←6), the identities request, and a
`publickey-hostbound-v00@openssh.com` signature — one per host-key
algorithm the crate verifies, so every signature-verification arm has a
real sshd KEX signature to check (RSA has no generated fixture: keygen is
seconds in a debug build). `git-push` is the same shape from git.
`git-sshsig` is `git commit -S` through the agent: identities then an SSHSIG
blob in the `git` namespace with `sha512`, no session, no bind.
`ssh-A-forwarded` is two hops with agent forwarding: connection 1 is the
outer hop; connection 3 is the forwarded channel, whose FIRST frame is a
session-bind with `is_forwarding = 1` (accepted by OpenSSH's agent, ←6 —
the broker taints instead), followed by the inner hop's own bind,
identities and signature — the forwarding taint's real input (connection 2
is the client's empty probe). `old-client-8.4p1` is OpenSSH 8.4p1 built in a
container: classic `publickey` with no bind and no host key (the pre-8.9
shape, `user` is `root` because the container logs into its own sshd), then
a modern `ssh-keygen -Y sign` SSHSIG.

Regenerate only deliberately — a re-recording changes every key and
signature, so the tap files must be re-recorded with it:

```sh
spikes/ssh-session-bind-survey/scripts/record-vectors.sh            # all legs; needs a Docker daemon for the 8.4p1 leg
spikes/ssh-session-bind-survey/scripts/record-vectors.sh ssh-ed25519 git-sshsig
```

The survey's own evidence under `spikes/ssh-session-bind-survey/results/`
is untouched by a recording run and stays covered by its hygiene guard.
