# future/0171 — A recipe cannot set up one touch per push

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. A gortyn/phase-6 allowance approves an ssh
> SIGNATURE for a key, host and user, made at login before git says whether
> it will fetch or push. So an allowance for `git@github.com` also raises a
> sheet for a fresh ssh login for a fetch, pull, clone or background clone
> (Claude Code clones its plugin marketplace over ssh right after `/login`,
> `future/0153`). Reusing that login raises no sheet (R2-Q09). One touch per
> push needs fetches to go around the allowance and fresh logins for pushes;
> the phase only DOCUMENTS the two setups that do it (P6-14),
> so each operator configures them by hand inside the sandbox. Raised at the
> gortyn/phase-6 Codex round (2026-09-29, Q14, the operator's ruling):
> manual setup is the ergonomic gap most likely to push people back to
> standing grants.
> **Trigger:** gortyn/6.5's measurement of sheets per harness session with
> and without the split setup, or the first recipe meant to push from a
> sandbox under an allowance.
> **Related:** `docs/prds/gortyn/phase-6-touch-approval.md` (Q14, P6-14,
> the flagship's arm 9), [future/0153](0153-a-harness-spends-the-brokered-ssh-agent-unprompted.md),
> [future/0170](0170-a-sandboxs-ssh-commands-cannot-be-reviewed-before-they-run.md),
> `proto/sandbox_control.proto` (`SshClientFiles`, tag 17).

## The two setups a recipe could write

- **Split transport.** Fetch over HTTPS, push over ssh:
  `remote.<name>.pushurl = git@github.com:<org>/<repo>` with an HTTPS
  `url`. Public repositories fetch with no credential; a private one needs
  a read-only token, which is standing authority by another name. The
  recipe would write the git config into the workspace.
- **Split key.** A standing record for a read-only key (a per-repo deploy
  key) serves fetches; the write key sits under the allowance and is chosen
  per host alias (`Host github-push` with `IdentityFile <write key's .pub>`
  and `IdentitiesOnly yes`, and a `pushurl` naming the alias). Tag 17
  already delivers the sandbox's `ssh_config`; it carries no public-key
  file, so the alias needs a new `SshClientFiles` field. That field is
  additive: an old entrypoint ignores it and the alias then names a missing
  file. The push fails closed only when that file is the alias's ONE
  identity (`IdentitiesOnly yes`) and no shared connection is open
  (Codex round 2's R2-Q09): `IdentityFile` lines add up, and a multiplexed
  connection authenticates nothing anew.

Either setup also needs connection sharing OFF for the push host
(`ControlPath none`): an approval covers one ssh login, so a push over an
already-open connection raises no sheet. The recipe writes that line too;
it is a cooperative setup, not enforcement against a sandbox that keeps a
connection open (per-command review is `future/0170`'s).

Key ORDER alone does not work: ssh logs in with the first key the forge
accepts, so a read-only key listed first makes a push fail rather than ask.

## The shape

A recipe field naming the setup (split transport, or split key with the
two keys) that `recipe_launch` turns into the workspace's git config and
tag 17's files, with the flagship's arm-9 session as its test: fetches and
background clones raise no sheet, and each push raises exactly one.

## The trigger fired: gortyn/6.5 measured both setups (2026-10-06)

The flagship's arm 9 set up the split key BY HAND, as this entry says each operator must: an ssh
config in the guest's mounted home with one alias per key (`IdentityFile
/workspace/keys/<key>.pub`, `IdentitiesOnly yes`, `ControlPath none`), the public keys in the
workspace (tag 17 carries no key file), a push URL naming the write key's alias, and github-2's key
re-added to GitHub READ-ONLY under its standing grant. Sheets per scripted session of 8 logins:
**8** without the setup, **2** with it (the pushes; the 6 fetch-class logins went to the read-only
key). A real `claude -p` session under the setup raised 2 for its 2 pushes and none for its 2
fetch-class logins.
With sharing on, two pushes over one connection raised **1** (`results/M6.5-real-fleet.md`). The
setup works; writing it by hand is still the gap this entry is for.
