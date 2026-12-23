# owed/release-readiness/t9/169 — Nothing checks that a changed runtime version also changed its source

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** before or with the next Node.js or Bun bump (operator, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from the local review round of t13/72's second PR

## The gap

`tools/licences/components.json` names, for each part that no package manager carries, its `version` and its
`sources`: a URL with a sha256, or a git commit. Nothing compares the two. Three parts of the guest images have
the gap: Bun, Node.js and the Linux kernel.

The guest build does compare `version`: it asks Bun and Node.js in the image, and takes the kernel's from
`build-kernel.sh`. So a bump that forgets `components.json` stops there. A bump that changes `version` and leaves
`sources` does not stop anywhere. `source-archive.py` then fetches the old source, whose sum is right, puts it in a
folder named after the new version, and its check passes. The archive that we publish beside the image holds the
wrong source. This was read in the code, not run.

## Bounds

- Today's entries are right: this is about the next bump.
- Bun's WebKit and TinyCC cannot be left behind alone: the fetch stops unless Bun's own source names their commits.
- Debian's packages are not concerned: their versions come from the image.
- The AppImage's parts change with the pinned tooling and are not this item.

By hand until it is fixed: a bump changes these in `components.json`, in the same commit as `version`:

- **Node.js:** `file`, `url` and `sha256`, the sum from `https://nodejs.org/dist/v<version>/SHASUMS256.txt`.
- **Bun:** the commit of the tag `bun-v<version>`; the WebKit and TinyCC commits that this commit names in
  `scripts/build/deps/webkit.ts` and `tinycc.ts`; the three `file` names; and `texts/bun-LICENSE.md`, if upstream
  changed it.
- **The kernel:** `file`, `url` and `sha256`, the sum that both guests' `build-kernel.sh` pin.

The reviewer of a bump reads that list against the diff.

## Candidate fix

- `source-archive.py` refuses an entry whose `version` is a number and whose first source's `file` does not contain
  it. A few lines and one row in `scripts/test-source-archive.sh`. It catches the forgotten bump of all three.
- For Bun also the commit: `bun --revision` prints the version and the first nine digits of its commit, so the
  guest build can compare them with `components.json`. It catches a file renamed over an old commit.
