# owed/release-readiness/t9/21 — a plumbing rewrite skips commit signing and the commit-msg hook
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester. The ruleset already refuses an unsigned commit
> on every branch; what remains is the residual list (tag pushes, a disabled ruleset, the signed
> twins not durable), which the item gives to T9's RELEASE triage and says nothing waits on
> (rr-owed-bulk-1117-1).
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
  signed commit reads `N` too. On such a host, test presence instead: a signed commit's header
  holds a `gpgsig` line (`git cat-file commit <sha> | sed '/^$/q' | grep -q '^gpgsig'`). The
  server's ruleset verifies either way.
- **No local pre-push check** (operator, 2026-10-23). The signed-commits PR built one (a
  `signatures` lane in `.githooks/pre-push`, rows 21–35 of its table), then removed it before
  merge: it only made the server's refusal happen earlier, on the pusher's clone, and the fix
  either way is the same (sign the commit, push again). It was not worth its complexity (an awk
  walk with locale and partial-failure handling, and three wrong attempts at re-sign advice). The
  code is in the PR's history: `git show 165385b3:.githooks/pre-push`.

## The residual

- The ruleset does not evaluate ancestry (the drill), so history that already holds an unsigned
  commit still pushes. That is how `main` keeps the pair.
- A ruleset set to `disabled` (its rollback) reopens every branch but `main`, which classic
  protection still guards. Nothing local stands in for it.
- The ruleset (target: branch) never judges a tag push, so any tag push can carry an unsigned
  commit in. This residual grew when the local check was removed: it judged a pushed tag's commits.
- The signed twins are not durable (the audit note).

## Bounds

T9's RELEASE triage (the track's close) owns this item and rules its fate. Nothing here waits on
it: the ruleset and main's classic requirement are already live.

## Candidate fixes

- A CI check over a PR's new commits. Worth it only if the ruleset is ever disabled for long;
  rule B (the operator's fix-round rule of 2026-10-16: the simplest correct fix, no new
  mechanism) keeps it out while the ruleset enforces.
- Keep the signed twins under a ref on GitHub (a tag, say), so the audit note stays checkable
  after a gc of the operator's clone.
- A local pre-push check, for an earlier failure than the server's. Built and removed in the
  signed-commits PR (above); its code and measurements, including why `%G?` can read `N` for a
  signed commit on a host that cannot verify, are in that PR's commit log.
- Safe re-sign guidance for an older unsigned commit. The server's GH013 refusal gives no recipe,
  and three attempts in the signed-commits PR were wrong, each in a merge-of-main edge (a rebase
  across a merge of main can copy main's commits); the measurements are in its commit log.
- A ruleset that requires signatures on tag pushes too (target: tag), which only the operator can
  decide.
- Accept the residual as stated.
