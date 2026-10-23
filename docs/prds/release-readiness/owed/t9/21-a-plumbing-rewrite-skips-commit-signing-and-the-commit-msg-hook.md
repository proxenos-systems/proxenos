# owed/release-readiness/t9/21 — a plumbing rewrite skips commit signing and the commit-msg hook
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-10-23 — the release-readiness coordinator after #619's merge, by the operator's rulings of 2026-10-23 (lift main's signature requirement for that one merge, and make sure it never happens again); written up by the t9/21 builder (the signed-commits PR)

## The gap

A commit made or remade with plumbing, `git commit-tree` + `git update-ref`, is unsigned unless
`commit-tree` is given `-S`: it never reads `commit.gpgsign` (measured 2026-10-23: a `commit-tree`
commit made under `commit.gpgsign=true` carries no `gpgsig` header). `update-ref` runs no hook, so
the commit-msg hook (the trailer order, the message's address check) never sees the message
either. Porcelain (`commit`, `commit --amend`, `rebase`, `cherry-pick`) honours `commit.gpgsign`;
`commit`, `commit --amend` and a `rebase` reword also run the hook, but a plain pick (`rebase` or
`cherry-pick`) does not (measured 2026-10-23).

## The audit note

On 2026-10-14 the gortyn/8.3 builder rewrote two commit messages on gortyn/phase-8 that way. Each
rewrite has the same tree as the signed commit it replaced:

- `519c1dcaa2378a4c9dd14b13874543c5f238b658`, unsigned, replaced the signed
  `d07d378a2e53d4d1e8eee912328b8e6cd833b0fb`; tree `98e3aef0c0f11d297417df3b80cfdf1de2636cb7`;
  "fix(daemon): the Windows door's accept loop retries a failed accept instead of releasing its
  name (gortyn/8.3)".
- `78f0907fd7cbd69a78313d0c422b2d7b286b9398`, unsigned, replaced the signed
  `3602c20f9a98c32b36f601be7d1aa41a7326710b`; tree `abdf4be18d858d96bb0262da3afdcdba2daa98ce`;
  "test(daemon,ssh): round-1 minors: the test seam's reach stated exactly, an ANSI-free e2e log, a
  longer CLI wait (gortyn/8.3)".

Both reached `main` in #619's merge, `c7acab73` (2026-10-23). GitHub reads them as unsigned.
main's classic branch protection requires signatures and refused #619 (BLOCKED). The operator
approved lifting that requirement for the one merge, and it was re-enabled right after it (GET:
`enabled: true`). A history rewrite was judged overkill: 137 commits descend from the pair on the
phase branch, up to its tip `8fffbcc3`, and evidence records cite later revs. **The two commits
stay in `main`'s history permanently, by decision.**

The signed twins were never pushed: GitHub has no commit at either SHA (the commits API answers
422, checked 2026-10-23). They survive only as unreferenced objects in the operator's clone, which
a `git gc` will drop in time. The durable link is the trees: they are on `main`, as the trees of
the unsigned pair.

## What is applied

- **Ruleset 25714354**, "all branches — signed commits", created 2026-10-23: target branch,
  include `~ALL`, enforcement active, no bypass actors, one rule (`required_signatures`). The
  same-day drill:
  - A push of the existing tip `8fffbcc3`, whose history holds the unsigned pair, was ACCEPTED.
    The rule checks the commits a push adds, not their ancestry.
  - A new unsigned commit (`commit-tree` on `8fffbcc3`) was REJECTED: "GH013 … Commits must have
    verified signatures".
  - The drill branch was deleted.

  Its config, rollback and the classic-protection note are in
  [`docs/release-engineering-followups.md`](../../../../release-engineering-followups.md),
  "Signed commits on every branch". main's classic `required_signatures` stays on beside it.
- **The builder agents' rule** (operator, 2026-10-23): every commit is signed, and commits are made
  and remade only with porcelain, never `commit-tree` + `update-ref`. Before each push,
  `git log --format='%h %G?' <base>..HEAD` must show no `N`. That is the pusher's own check, and
  it holds only on a host whose config can verify: with `gpg.ssh.allowedSignersFile` unset, a
  signed commit reads `N` too.
- **The pre-push hook's `signatures` lane** (the signed-commits PR, rows 21–36 of
  `.githooks/pre-push-table.sh`). Each commit a push adds that no remote-tracking ref holds
  (nor, for an updated ref, its old remote tip) must carry a `gpgsig` header. A commit without
  one (what `%G?` reports as `N`) blocks the push. The refusal names it and gives
  `git commit --amend -S` for the newest commit; for an older one it warns that a rebase across
  a merge of main can copy main's commits, and gives no one-line recipe (see Candidate fixes).
  The lane tests presence only, and the ruleset verifies. It does not use `%G?` itself, because
  on a host that cannot run the verifier, `%G?` reads `N` for a signed commit too. Two such
  hosts: SSH signing with `gpg.ssh.allowedSignersFile` unset, and OpenPGP with no `gpg` (both
  measured 2026-10-23). This is a host-config fact, not universal: mac-dev sets the file and
  reads `G`. No CI job: the ruleset already enforces on every branch.

## The residual

- The ruleset does not evaluate ancestry (the drill), so history that already holds an unsigned
  commit still pushes. That is how `main` keeps the pair.
- A ruleset set to `disabled` (its rollback) reopens the server side. The local lane then
  remains, and `git push --no-verify` skips it, along with every other pre-push lane.
- The local lane checks presence, not validity: a commit with a bad signature passes it, and the
  ruleset refuses it.
- The local lane leaves out whatever a remote-tracking ref holds, so a commit held only by another
  remote's ref, or by one the server has since deleted and this clone has not pruned, passes it;
  the ruleset is expected to refuse it if it is unsigned (assumed from the drill, not drilled for
  this case).
- The ruleset (target: branch) never judges a tag push; the local lane judges one anyway, stricter
  on purpose, so only a tag push made with `--no-verify` carries an unsigned commit in unjudged.
- The signed twins are not durable (the audit note).

## Bounds

T9's RELEASE triage (the track's close) owns this item and rules its fate. Nothing here waits on
it: the ruleset, main's classic requirement and the lane are already live.

## Candidate fixes

- A CI check over a PR's new commits. Worth it only if the ruleset is ever disabled for long;
  rule B (the operator's fix-round rule of 2026-10-16: the simplest correct fix, no new
  mechanism) keeps it out while the ruleset enforces.
- Keep the signed twins under a ref on GitHub (a tag, say), so the audit note stays checkable
  after a gc of the operator's clone.
- An automated re-sign recipe in the refusal, measured safe across the merge-of-main shapes. Three
  attempts at re-sign advice in the signed-commits PR were wrong, each in a merge-of-main edge; the
  measurements are in its commit log.
- A ruleset that requires signatures on tag pushes too (target: tag), which only the operator can
  decide.
- Scope the lane's exclusion to the pushed remote when it is origin (`--not --remotes=origin`), so
  that an origin push judges a commit only another remote's ref holds. It would refuse a commit the
  server holds only under `refs/pull/*` that this clone holds only under another remote's ref, with
  `--no-verify` the only way out.
- Accept the residual as stated.
