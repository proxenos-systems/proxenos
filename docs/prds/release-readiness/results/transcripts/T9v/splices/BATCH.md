# T9v: the splice batch the close text cites

Every splice is a patch file against the code head `c4de30de` (`tools/evidence/evidence.mjs`, sha256 `be6e4fc2a52c4346…` unspliced), applied with `git apply`, checked to land as made (`git diff | cmp`), run once with `panoptest run evidence-self-test --root <abs worktree>` (panoptest 0.6.0-dev, build `804cc6b`, mac-dev), and reversed under a trap.

WEAK BY CONSTRUCTION: the suite's parser is generic, so panoptest grades every run `evidence: weak` with `counts: {}` (exit code only), and a broken harness would read VIOLATED like a real red. Each row therefore gives the first `ERROR` line of the run's stderr as panoptest stored it (`panoptest output <id> --stream stderr`). That line names the self-test case that failed, and every one is the case aimed at its splice.

| splice | what it breaks | patch sha256 (16) | spliced file sha256 (16) | run id | verdict | first failing line |
|---|---|---|---|---|---|---|
| S01 | the collector drops the last cited id's line | `8875f161005ac754` | `38adbf197d5458a9` | `20261104-075135Z-54070-000000` | VIOLATED | `ERROR: self-test: the clean fixture failed: ["T1.1: results/transcripts/T1.1/evidence/verdicts.jsonl has no verdict for 20260101-000000Z-1-000001, whi…` |
| S02 | `validate` skips the cited-without-line check | `8ca6f72f7f9eea1a` | `4e75ed60c42f3102` | `20261104-075135Z-54273-000000` | VIOLATED | `ERROR: self-test: a verdict dropped was not refused (problems: [])` |
| S03 | the exemption inverted | `0fb83f3eb5d4de9f` | `f1dffcd24d8c9cc4` | `20261104-075138Z-55912-000000` | VIOLATED | `ERROR: self-test: a cited record without its verdicts was not refused (problems: [])` |
| S04 | a missing file passes | `c94d80a55a95d4a5` | `207ad1a14a0d3d9c` | `20261104-075140Z-57551-000000` | VIOLATED | `ERROR: self-test: a cited record without its verdicts was not refused (problems: [])` |
| S05 | the local-path refusal off | `89907bd7d69a75cd` | `3299b1912331b16b` | `20261104-075143Z-59132-000000` | VIOLATED | `ERROR: self-test: the root before a colon was not refused` |
| S06 | the home shortened before the worktree root | `6f3a61dae987f63c` | `5d85bf27564827eb` | `20261104-075143Z-59324-000000` | VIOLATED | `ERROR: self-test: collected {"results/transcripts/T1.1/evidence/verdicts.jsonl":"{\"id\":\"20260101-000000Z-1-000001\",\"show\":{\"context\":{\"config…` |
| S07 | the exemption falls back to the bare name | `d7a2ae48efea4a3f` | `4dac1974624d7414` | `20261104-075144Z-59519-000000` | VIOLATED | `ERROR: self-test: another scope's T1.1 excused this one: []` |
| S08 | the first scope wins on a shared name | `7de58df5a7dca662` | `7c53d1ccc9bc9641` | `20261104-075147Z-61641-000000` | VIOLATED | `ERROR: self-test: a record registered in two scopes was not refused` |
| S09 | shortening ignores path boundaries | `0e74105684dd0c4d` | `fbf910948dfad563` | `20261104-075150Z-64026-000000` | VIOLATED | `ERROR: self-test: a sibling path was rewritten: {"id":"20260101-000000Z-1-000001","show":{"context":{"config_root":"<worktree>"},"run_id":"20260101-00…` |
| S10 | the order unchecked | `9f336351892868a5` | `03befa1b793fb1fe` | `20261104-075151Z-64213-000000` | VIOLATED | `ERROR: self-test: verdicts out of the close texts' order was not refused (problems: [])` |
| S11 | another host's home written | `fb3d01599497a826` | `c6c9cdcbef9c01da` | `20261104-075153Z-66193-000000` | VIOLATED | `ERROR: self-test: another host's home (/home/box/fleet/x) was not refused` |
| S12 | `--out` overwrites | `5fed1175ff1690d5` | `c76314f61b72ca81` | `20261104-075154Z-66414-000000` | VIOLATED | `ERROR: self-test: --out over an existing file was not refused (status 1, stderr "ERROR: T1.1 is in no evidence-registry.json — register its anchor fir…` |
| S13 | a closed record's salvage unchecked | `c8e033cc784e562e` | `e08272c8138384ed` | `20261104-075158Z-69201-000000` | VIOLATED | `ERROR: self-test: a closed record's malformed salvage was not refused` |
| S14 | `validate` allows a shared name | `33ecc579d27c4255` | `580837bfe5050c0b` | `20261104-075202Z-71537-000000` | VIOLATED | `ERROR: self-test: validate passed a name two scopes register` |
| S15 | only exit 0 collected (a VIOLATED run is lost) | `1f9d43d5a9edd8ea` | `788d8a4c2c854521` | `20261104-075205Z-74003-000000` | VIOLATED | `ERROR: self-test: show exit 2 ("{\"run_id\":\"i\"}", "") read as "gap", not "{\"run_id\":\"i\"}"` |
| S16 | the local-path refusal only at a path boundary | `a9e7cab9c948af69` | `4cd6975844e4152b` | `20261104-075209Z-76896-000000` | VIOLATED | `ERROR: self-test: a sibling of the home was not refused` |
| S17 | `show`'s output not required to be a verdict object | `10156879814bab7a` | `f71e6138ce465b72` | `20261104-075210Z-77102-000000` | VIOLATED | `ERROR: self-test: show exit 4 ("", "panoptest: meta.json is corrupt") read as "", not "gap"` |
| S18 | the home pattern anchored to a path's start | `3190a0ee2e77ce75` | `a1802c016057efc8` | `20261104-075214Z-79894-000000` | VIOLATED | `ERROR: self-test: another host's home (/mnt/c/Users/someone/x) was not refused` |
| S19 | an open record's extra verdicts file unchecked | `80e3a5ce552f749f` | `1639c7b07c150f9c` | `20261104-075214Z-80139-000000` | VIOLATED | `ERROR: self-test: an open record's malformed extra verdicts file was not refused (problems: [])` |
| S20 | the order check gated on no other problem | `e9e0b7da1ec01382` | `4ea0fe59f296c544` | `20261104-075217Z-82213-000000` | VIOLATED | `ERROR: self-test: a reordered file with a bad line reported ["T2.1: results/transcripts/T2.1/evidence/verdicts.jsonl:1: verdict.kind is \"passed\", no…` |

Control, the unspliced head on a clean tree (`git.dirty` false): `20261104-075220Z-84239-000000` MET.

The `/home/…`, `/mnt/c/Users/…` and `/srv/…` strings quoted in the failing lines are the self-test's synthetic fixtures, not local paths.

Earlier batches (at `e7ae7383`, `f9124dfb`, `7662d15e`, `0ffcb6e7`, `a89a5bdc`, `3130f592`, `f4660ef6` and `b25d259b`) ran before later fixes and are superseded; they are not cited.
