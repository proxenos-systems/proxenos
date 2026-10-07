# future/0208 — The approval sheet cannot name the git repository

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A gortyn/phase-6 sheet asks to "sign in to github.com as "git"
> for sandbox … with key … — one signature". The signature it asks for is ssh's USERAUTH,
> which happens before git names a repository: git sends its command (`git-receive-pack
> 'org/repo'`) on a channel opened after authentication. So the broker cannot know which
> repository the login is for, or whether it will fetch or push, and an injected push to another
> repository on an allowed host raises the same sheet as the push the operator expects. Today's
> limiter is the key's scope at the forge: the two gortyn/6.5 keys whose allowances cover a login
> are write deploy keys on ONE repository (`agent-door-scratch`), so GitHub refuses any other. A key on a user account
> reaches every repository that account can write, and the sheet would not say so. Raised by a
> side agent during the gortyn/6.5 demo prep (2026-10-06, the day log's 12:40 PDT entry: owed at
> the close).
> **Trigger:** an allowance on a key that is not a per-repository deploy key, or the reviewing ssh
> door ([`0170`](0170-a-sandboxs-ssh-commands-cannot-be-reviewed-before-they-run.md)).
> **Related:** [`0170`](0170-a-sandboxs-ssh-commands-cannot-be-reviewed-before-they-run.md) (the
> only door that sees the command), [`0171`](0171-a-recipe-cannot-set-up-one-touch-per-push.md)
> (the split setups), [`0153`](0153-a-harness-spends-the-brokered-ssh-agent-unprompted.md) (the
> three layers: grant, forge, human); `crates/proxenos-daemon/src/approval/sheet.rs`
> (`SheetDraft::finish`).

## What a touch approves today

One ssh login, with a key, to a host, as a user, for a sandbox and its recipe. Everything that
login then does (any repository the key can reach, fetch or push, any number of operations on a
shared connection) rides on that one approval (R2-Q09). The forge decides what the key may
reach; the sheet cannot.

## Options, none chosen

1. **Say it on the sheet.** The login phrase gains the limit, for example "sign in to github.com
   as "git" (any repository this key can reach)". Cheap, honest, and it does not shrink what is
   approved. The sheet's length cap (`MAX_SHEET_CHARS`) has to absorb the phrase.
2. **Recommend the deploy-key setup.** The operator guide says an allowance key should be a
   per-repository deploy key, which makes the forge's scope the repository. It is advice; nothing
   checks it.
3. **The reviewing door** ([`0170`](0170-a-sandboxs-ssh-commands-cannot-be-reviewed-before-they-run.md)).
   proxd terminates the sandbox's ssh and sees the command, so the sheet could name the
   repository and the operation. It is the only option that changes what is approved, and the
   most expensive.
