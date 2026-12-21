# Answered stops

A disclosure-scan line that stops a commit or a pull request, but is not a real
leak (a test fixture, a documented example), passes once a maintainer's ruling
answers it. The answer is a line in this directory, in the pull request's own
diff, so its reviewers see exactly which stops it waives and by which ruling.

A JUDGE line (a uuid, for one) fails nothing: `scripts/checks.sh range` lists
it as JUDGE even when a line here names it, and `post` reads no answered file;
only `staged` shows an answered one as info.

**The file:** `docs/decisions/answered/<branch>.tsv`, the branch name with `/`
read as `-` (branch `chore/checks` is `chore-checks.tsv`). One line per answered
stop, four tab-separated fields:

```
class<TAB>place<TAB>sha256 of the matched line's full text<TAB>ruling id
```

- `class` and the hash are the ones `scripts/checks.sh` prints for the stop
  (its report's `## Stop keys` section).
- `place` is the file path, or `message of <commit sha>` for a stored commit
  message (`message` for the message the commit-msg hook judges, before the
  commit has a sha).
- The ruling id must have its row in `docs/decisions/rulings.md` or a fragment
  under `docs/decisions/pending/`; a line naming an id with no row is itself a
  stop and answers nothing.

**Who may answer a stop:** a maintainer, by a ruling in the ledger. A line added
in a pull request is a waiver: `scripts/checks.sh range` lists every one the
range adds in its own section, with the verdict `WAIVERS ADDED: n`, and it is
reviewed as a waiver, not as a formality.
