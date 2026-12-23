# owed/release-readiness/t9/169 — Nothing checks that Bun's pinned commit is the one of its version

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** before or with the next Bun bump (operator, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from the local review round of t13/72's second PR

## The gap

`tools/licences/components.json` names, for each part that no package manager carries, its `version` and its
`sources`: a URL with a sha256, or a git commit. Since #1033 `source-archive.py` refuses an entry whose `version`,
when it is one word, is missing from its first source's `file` name or from that source's address. That closed the gap
for Node.js and the Linux kernel, whose address holds the version.

Bun's source is a git commit, and a commit does not show its version. A bump that changes `version` and the `file`
names and leaves the commits does not stop anywhere: `source-archive.py` fetches the old source, puts it in a folder
named after the new version, and its check passes. The archive that we publish beside the image then holds the wrong
source. This was read in the code, not run.

## Bounds

- Today's entries are right: this is about the next bump.
- Bun's WebKit and TinyCC cannot be left behind alone: the fetch stops unless Bun's own source names their commits.
- The check looks for the version anywhere in the file name and address, so a move to an older version whose number is
  the start of the old one, 6.18.70 to 6.18.7, would pass with the old source. A move to a newer release does not do
  that.
- Debian's packages are not concerned: their versions come from the image.
- The AppImage's parts change with the pinned tooling and are not this item.

By hand until it is fixed, a Bun bump changes these in `components.json`, in the same commit as `version`: the commit
of the tag `bun-v<version>`; the WebKit and TinyCC commits that this commit names in `scripts/build/deps/webkit.ts`
and `tinycc.ts`; the three `file` names; and `texts/bun-LICENSE.md`, if upstream changed it. The reviewer of a bump
reads that list against the diff.

## Candidate fix

`bun --revision` prints the version and the first nine digits of its commit, so the guest build can compare them with
`components.json`. It catches a file renamed over an old commit.
