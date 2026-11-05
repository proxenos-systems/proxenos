# T13k splices — the shipped `verdicts` pins (#805's delta round)

A fresh non-author verifier spliced the shipped tool's five pins, one splice in the tree at a time,
under panoptest `evidence-self-test` (expect pass, absolute `--root`). The runs were at
`c7eb62bc`, this PR's delta-round fix commit before its message was finalized. The final commit's
`tools/` is byte-identical (`git diff c7eb62bc <final> -- tools/` is empty). Each patch below
passes `git apply --check` against the final head.

| Patch | sha256 | What it breaks | Run | Verdict |
|---|---|---|---|---|
| `S1-two-host-flat.patch` | `f38a1d3d43000da5e0d95c36d63354e051d82c2cb2e64890692aa34b7f7a88d7` | the named homes not flattened (two-host) | `20261104-225936Z-88557-000000` | VIOLATED |
| `S2-windows-gate.patch` | `993a021f6310321f4b60936525cf610d4fde50ae492a97c7f0d5854573f2123d` | `\` accepted for any path | `20261104-225951Z-89143-000000` | VIOLATED |
| `S3-verbatim-prefix.patch` | `b5545ac026916550348762a253ada8cc8772996760b8a8165eb86b6896f2e4c0` | `\\?\` stripped before a drive path | `20261104-230002Z-89771-000000` | VIOLATED |
| `S4-local-home-left.patch` | `ee9ffcf4d519564c5bffe4f864eb66f317b988d40413505956ac425e29de7373` | the local home kept in the shortening but dropped from the refusal | `20261104-230013Z-90420-000000` | VIOLATED |
| `S5-keys-walked.patch` | `7317e5d61e097829c8a9856355b460595212ce796ce913f59f31e958007f4d2b` | object keys not checked | `20261104-230022Z-91133-000000` | VIOLATED |

Control, on the clean tree: `20261104-225916Z-81211-000000` MET.

- **Predictions:** frozen before the first patch existed, sha256
  `b3c5ac022d5085d3ddbf6102756bcc63286262dae3affe8314ffc2ab33ab53bd`, mtime 2026-11-04 14:58:37 PST.
  Every verdict and first-tripping case matched them.
- **S4:** trips first on "a local-home sibling in an object key", which also needs the local home
  in the refusal. So the "checked" half is shown through that case, and the value case after it
  is not reached.
- **Not checked in:** the predictions and the verifier's RESULT (sha256
  `fe9853864a3bbe837d5c46e59fe83984f04a87ae56b284887a7b27d69954c396`). They hold the worktree's
  local paths, so they are kept beside the session report in the operator's archive.
- **Superseded:** this batch replaces the review round's batch at `8ce9f684` (runs
  `20261104-224720Z-82567-000000` control, `…224742Z-89764…`, `…224747Z-90110…`,
  `…224747Z-90439…`, `…224748Z-90854…`; predictions sha256
  `fc8408756a6fb1e0bca168e574b80422db604c0ab8c1ae52ef98d700125f0a8d`). That batch's commit is no
  longer reachable, and two of its patches no longer apply after `targets` was reordered.
