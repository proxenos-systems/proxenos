# Touch ID approval for a sandbox's SSH signatures (macOS)

This guide is for the operator of a Mac seat. It covers how a sandbox on this
Mac can ask you, with Touch ID, to approve one SSH signature at a time, using a
key that no standing grant covers. It also covers how to write the grant that
allows this (an **allowance**), what the agent inside the sandbox sees, and how
to back out.

The words on the phone, on the Touch ID sheet and in the notices are quoted
from the code. To approve with a YubiKey instead, on Linux or a Mac, see the
[YubiKey approval runbook](yubikey-approval.md).

## What it does

An **allowance** is an `ssh-signing` grant record marked human-in-loop. You
sign it on the phone in an ordinary grant ceremony, like any other grant. A
standing `ssh-signing` record lets its key sign with no one asked. An allowance
lets its key sign only after a person approves each use.

With grant enforcement at `on`, when a sandbox's agent asks this Mac's agent
door to sign with a key that only an allowance covers, and the sandbox is
allowed to ask, proxd shows a Touch ID sheet:

> proxenos-approval is trying to sign in to github.com as "git" for sandbox
> "demo-agent" (recipe claude-code #3f9a1c2d4e5f…) with key SHA256:9fT2…Qk — one
> signature; this ask uses one use of allowance "github-push-mac-dev".
>
> Touch ID to continue with proxenos-approval. [Cancel]

- **A touch signs once.** One touch approves one signature, and nothing else.
- **Cancel refuses** the request with `approval_declined`.
- **No answer refuses.** If nobody answers within the timeout (30 seconds by
  default), the request is refused with `approval_timeout`.
- **Each ask spends one use of a finite allowance, answered or not.** An
  unlimited allowance has no count, but every use still asks. Its sheet reads
  `this ask draws on unlimited allowance "<id>"` instead.
- **The sheet's text is proxd's.** The destination is named from your own
  `known_hosts` or pin store by its host key, never by anything the guest
  sends. A git signature reads `sign a git commit or tag (namespace "git")`.
- **One sheet at a time.** Asks wait their turn: first come, first served within
  a sandbox, taking turns across sandboxes.
- **Unanswered asks slow down,** for finite and unlimited allowances alike.
  Each ask that reaches its sheet and ends without an approval (declined,
  timed out, failed or withdrawn) holds that sandbox's next sheet back: one
  timeout after the first, doubling with each one in a row, up to 16 timeouts
  (8 minutes at the default). These are today's values. One approval resets the wait. Other
  sandboxes are not held back.
- **Keys a standing grant covers are unaffected.** They sign with no sheet,
  and they are tried first.
- **Only this Mac's own sandboxes ask.** A signing request that another seat
  forwards here is refused (`prompt_unavailable`). The phone's allowance card
  says so too: "Other seats' requests → refused".

What an allowance can tell apart is the key, the destination host (by its host
key) and the user, or the git namespace for a signature. It cannot tell a
`git fetch` from a `git push`: SSH signs once, at login, before the server
learns what the session will do. Nor does it see a command run after login.
[One touch per push](#one-touch-per-push) shows how to make pushes, and only
pushes, ask.

## Before you start

1. **A Mac with Touch ID and at least one enrolled fingerprint.** proxd needs a
   build that ships `proxenos-approval` beside it. With selfhost,
   `selfhost status` prints a line `approval      : helper present
   (builds/<sha>/proxenos-approval)` and whether a factor is enrolled.
2. **Enroll this Mac once, with the lid open:**

   ```sh
   ~/.proxenos/selfhost/bin/builds/<sha>/proxenos-approval enroll \
     ~/.proxenos/selfhost/state/approval/factors
   # proxenos-approval/1
   # ok …/approval/factors/macos_secure_enclave.json sha256:<factor fingerprint>
   ```

   (Outside selfhost: `proxenos-approval enroll <state_dir>/approval/factors`.)
   This makes a key in the Mac's Secure Enclave that only a currently enrolled
   finger can use. Enrollment refuses with `failed biometry_not_enrolled` when
   no finger is enrolled, and with `failed biometry_unavailable` when Touch ID
   is unavailable, for example with the lid closed. proxd reads the factor
   when an ask arrives, so no restart is needed, and its startup log names the
   factor's fingerprint.
3. **Enroll again after adding or removing a fingerprint.** A changed finger
   set retires the key, and asks fail `approval_failed` until you run
   `enroll … --replace`.
4. **Choose the timeout (optional).** In `<state_dir>/config.toml`:

   ```toml
   [approval]
   timeout_secs = 30   # 15, 30, 60 or 90; anything else refuses startup
   ```

   An `[approval]` table blocks a rollback below 0.29.0 (see
   [Rolling back](#rolling-back)).
5. **Arm the grant plane** (`[grants] enforce = "on"`), following the arming
   runbook (`docs/prds/gortyn/phase-1-grant-arming-runbook.md`). See
   [Postures](#postures) for what `audit` does with an allowance.
6. **Let a sandbox ask.** A sandbox asks only if you allowed it to. A recipe
   declares it with `--agent-approval prompt` beside `--agent-brokering` at
   `recipe register`. The default is `deny`, and proxd refuses `prompt` on a
   recipe without agent brokering or beside a forward target. A sandbox you
   create directly can carry the same permission in its agent-brokering
   capability.

   **Every `prompt` recipe on this Mac spends the same allowances.** An
   allowance names the seat as the requester, not a sandbox. So a recipe that
   runs a hostile payload, or a model you are evaluating, should declare no
   agent brokering, or `deny`.
7. **Update Proxenos Root on the phone before you sign your first
   allowance.** Older builds describe a human-in-loop record as one that
   "DENIES until one does", which is no longer true.

## Write an allowance

The composer is `mesh-root` in `spikes/iroh-mesh`. It edits your grants
manifest: the complete desired set, as in
`docs/prds/gortyn/phase-1-grant-ceremony-runbook.md` §3. It writes the edited
manifest to a new file and never overwrites one. You then compose the ceremony
from that file with `compose-request` as usual, and approve it on the phone.

**An unlimited allowance** is the usual setup: one for the seat, and every use
asks.

```sh
cd spikes/iroh-mesh
now=$(date +%s)   # read the clock once: a window one second over 90 days refuses
cargo run --bin mesh-root -- allowance new \
  --grants ~/grant-evidence/grants.json --out ~/grant-evidence/grants-2.json \
  --id github-push-mac-dev \
  --seat <this seat's device uuid> --subject-user <the actor_user uuid> \
  --not-before "$now" --expires-at "$((now + 90*24*3600))" \
  --key SHA256:<the key, from ssh-keygen -lf> \
  --kind userauth --user git \
  --dest-hostkey SHA256:<github.com's host key, from ssh-keygen -lF github.com> \
  --allow-self-requester \
  --unlimited
```

- **The flags are the binding's fields.** `--key` and `--kind` (`userauth`
  and/or `sshsig`) always. For `userauth`, also `--user` or `--any-user`, and a
  destination: `--dest-hostkey` once per host key, `--any-destination`, or
  `--allow-unbound-destination`. For `sshsig`, `--namespace` (`git` for commit
  signing). `--allow-self-requester` lets this seat's own sandboxes request.
  `--requester <uuid>` names a peer seat, but an allowance never asks for a
  peer: its requests are refused `prompt_unavailable`.
- **The window must fit the class.** `ssh-signing` records may last 90 days.
- **A capped allowance** uses `--uses N` in place of `--unlimited`. Each ask
  spends one use, answered or not, so size N in asks, not in pushes. There is
  no silent default: give exactly one of the two.

Then compose and approve:

```sh
cargo run --bin mesh-root -- compose-request \
  --installed <the current snapshot.bin> --existing <uuid> … \
  --relay '…' \
  --grants ~/grant-evidence/grants-2.json \
  --installed-grants <state_dir>/mesh/grant-set.bin \
  --out ~/grant-evidence/request.json
```

On the phone the allowance is a new card. Its `human in loop` row reads "An
allowance: each use needs a user-verified human approval at this seat, by any
factor enrolled there, asked only for sandboxes the owner allowed to ask; …",
and an
unlimited allowance's budget row reads "Unbounded — asks are not capped;
unanswered asks slow down".

**Reissue** an allowance to renew it, or to give a capped one new uses:

```sh
now=$(date +%s)
cargo run --bin mesh-root -- allowance reissue github-push-mac-dev \
  --id github-push-mac-dev-2 \
  --grants ~/grant-evidence/grants-2.json --out ~/grant-evidence/grants-3.json \
  --installed-grants <state_dir>/mesh/grant-set.bin \
  --not-before "$now" --expires-at "$((now + 90*24*3600))"
```

The reissue copies the INSTALLED record under the new id you name. It omits
the old id, and only the window and the budget may change; each is kept when
you leave it out. It refuses an old id that is not installed, a new id that is
installed or already in the manifest, and a manifest that edits the old
record. The phone pairs the two records into one card under "Reissued by this
ceremony (N)", showing `grant_id: old → new` and the window and budget that
moved. It pairs them only when nothing else in the signed records differs.
`reissue` works on a standing record too.

- **Never reuse a grant id.** Uses are counted by id, and a count outlives an
  omission by 30 days past the record's expiry. A reused id either carries old
  spends or starts fresh while the chain still holds them.
- **A reissue takes effect at install.** Uses spent under the old id stay
  recorded under the old id.
- **Raising or renewing a cap is a ceremony on the phone.** There is no local
  top-up.

**Convert to standing** (no one asked per use) by omitting the allowance and
adding a standing record. That is a widening, so it goes through the phone, and
the phone shows a revocation and an addition, never a reissue. A touch can
never make this change.

## One touch per push

Both approaches below are cooperative setup in the client: they decide which
connections reach the allowance's key. They are not enforcement. A sandbox that
keeps a connection open rides the one approval that opened it.

Since an allowance cannot tell a fetch from a push, route them differently, so
that only the push uses the allowance's key. Both setups push through one host
alias in the ssh config the sandbox's git uses, naming the key the allowance
covers:

```
Host github-push
    HostName github.com
    User git
    IdentityFile ~/.ssh/push.pub
    IdentitiesOnly yes
    ControlPath none
```

With an agent, `IdentityFile` may name the public key: ssh uses it to pick that
key from the agent.

- **Fetch over HTTPS, push over SSH.** Keep `origin`'s URL on HTTPS and push
  through the alias:

  ```sh
  git remote set-url origin https://github.com/<org>/<repo>.git
  git remote set-url --push origin git@github-push:<org>/<repo>.git
  ```

- **Or fetch with a read-only deploy key under a standing grant**, through a
  second alias, and push with the write key under the allowance:

  ```
  Host github-fetch
      HostName github.com
      User git
      IdentityFile ~/.ssh/deploy-readonly.pub
      IdentitiesOnly yes
  ```

  ```sh
  git remote set-url origin git@github-fetch:<org>/<repo>.git
  git remote set-url --push origin git@github-push:<org>/<repo>.git
  ```

- **One login per approval.** An approval covers one SSH login. Turn
  connection sharing off for the push host (`ControlPath none`), or a later
  push rides an earlier push's connection without asking.
- **Exactly one identity.** Give the push host `IdentitiesOnly yes` and ONE
  `IdentityFile`. This avoids **the key-order trap**: if a read-only key is
  offered first, the server accepts the login with it, and the push then FAILS
  as read-only instead of asking for the key that can write.

## What the agent sees

At `on`, a key that an allowance covers is listed to a sandbox that can ask
with this comment, which OpenSSH prints when a signature is refused:

```
sign_and_send_pubkey: signing failed for ED25519 "SHA256:9fT2…Qk proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal" from agent: agent refused operation
```

A sandbox that cannot ask sees `proxenos: some uses may not be available to
this sandbox; why: /run/proxenos/agent-refusal` instead. Every other key the
sandbox is shown, and every key at `off` and `audit`, carries that second
pointer too, because some requests are refused at every posture.

**The notice, for harness authors.** Every refusal leaves a line in
`/run/proxenos/agent-refusal` inside the sandbox, the newest first:

```
proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=approval_timeout key=SHA256:9fT2…Qk timeout_secs=30 meaning="the operator did not approve within the timeout; ask your user before retrying"
```

- **It holds this sandbox's refusals,** one line for each key and reason, each
  with the latest time it happened. `at=` is that time, in UTC, to the second.
- **Read every line, not only the first.** After a decline, a second try with
  another key puts its own refusal on top; the decline is still below it.
- **A line stays until a newer one of the same kind replaces it.** A decline can
  still stand there after you have said yes to a later request, so compare the
  times. The line doesn't name the destination: a second decline of the same key,
  for another server, replaces the first.
- **Keys that no grant covers for this sandbox share one line per reason,**
  which names the latest of them. So do all keys at `off`, and any past the
  first 16.
- **Find your request's lines by what is new.** Read the file before the request.
  After a refusal, poll briefly until a line is new or has a later `at=`, then read
  every such line; they can also belong to other keys or requests. If nothing
  changes, read the lines with your key. Don't compare `at=` with your own clock:
  it is the host's, and a VM's can differ. `key=-` names no key, and a shared line
  names only the latest one.
- **Every value comes from a fixed list.** Nothing in the line is a byte from
  the guest, except the fingerprint of the key the request named. `key=` and
  `timeout_secs=` are `-` when they do not apply.
- **The reasons an allowance adds, with their `meaning=`:**

  | `reason=` | `meaning=` |
  |---|---|
  | `prompt_unavailable` | this sandbox may not ask for approval; the request is outside what was pre-approved |
  | `approval_timeout` | the operator did not approve within the timeout; ask your user before retrying |
  | `approval_declined` | the operator declined this request; do not retry it or use this key for the same destination again, in any command, without asking your user |
  | `approval_failed` | the approval factor did not approve this request; tell your user |
  | `approval_withdrawn` | withdrawn before an answer: the client disconnected or this seat is stopping; a retry asks again (and spends another use of a finite allowance) |
  | `budget_exhausted` | the grant covering this request has no uses left; do not retry until it is reissued; ask your user |

- **Do not retry blindly.** Each ask spends a use of a finite allowance, so a
  retry loop drains it. The meanings say when to ask your user instead.
- **VM sandboxes need this release's guest image.** On AVF and Firecracker the
  notice reaches the guest over the control channel, so those sandboxes need
  a guest image from this release. Windows sandboxes have no agent door.

## Postures

`[grants] enforce` decides what an allowance does:

- **`off`:** nothing is evaluated, and keys sign as before. No sheet.
- **`audit`:** no sheet. The signature proceeds and the audit chain records
  that it would have asked. A would-be ask still spends a use of a finite
  allowance, so never soak an allowance at `audit` first. The app's Grants
  pane says so.
- **`on`:** the sandbox's permission decides. `deny` (the default) is refused
  `prompt_unavailable`, and `prompt` raises the sheet. A seat with no enrolled
  factor refuses `prompt_unavailable` too; a Linux seat has no Touch ID, so it
  asks only with an enrolled YubiKey.

## Rolling back

- **Remove `[approval]` before rolling back below 0.29.0.** An older proxd
  refuses to start on a config table it does not know.
- **A selfhost rollback keeps each build's helper with its daemon.** Each build
  lives in its own `bin/builds/<sha>/`, with `proxenos-approval` beside its
  `proxd`.
- **Stop the sheets without a ceremony.** Remove EVERY file in
  `<state_dir>/approval/factors/`: `macos_secure_enclave.json` and any
  `yubikey_piv-*.json`, since an enrolled YubiKey keeps asking without Touch
  ID. proxd reads the directory per ask, so every ask from then on is refused
  `prompt_unavailable`, and nothing else changes. Re-enrolling Touch ID later
  makes a new key. Re-registering a recipe
  with `deny` reaches only sandboxes launched afterwards, because a running
  sandbox keeps the permission it was launched with.
- **Withdraw an allowance** by omitting it at the next ceremony. Revocation is
  by omission. For the posture tiers (`audit`, then `off`), see §5 of the
  arming runbook.
