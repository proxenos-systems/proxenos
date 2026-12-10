# #920 ONE cited batch: predictions at eba288d0 (fc-selfskip)

Tree under test: branch fix/fc-live-require-switch at eba288d094a3630e2dbe72547732f6da6e8c13ea
(D1, rr-920-split-1): the declared final head for code, after review rounds closed at
rr-920-d2-close-1. D1 changes only the live-tier step's comment in ci.yml (4 lines for 4), the
runner doc, owed t13/139's Bounds and one ledger row; it changes no code and no gate-table line.
CI at D1: the clerk's report (pending when this was written). This batch SUPERSEDES the one at
d22482d9 (rr-920-final-docs-1). That batch is kept as uncited history in
<git-ignored>/cited-920-d22482d9/ and <git-ignored>/history-d22482d9/, and nothing in it is cited.
Clean tree (`git status --porcelain` empty) at the start of each half. Every splice is a patch
from <git-ignored>/splices/, applied with `git apply`, checked to land as made (`git diff -- <file> |
cmp -s - <patch>`, so no offset), and reversed by `git apply -R`, also on any exit (trap).

## Half 1: odin, S1-S4 + control (Linux-only pins; panoptest `discriminate`)

Driver: <git-ignored>/odin/fc-odin-run.sh 3ad69538fb5fe40df6a297e4201291c0325cc9d2ddd33b5ad3732e5423b7ceeb
(unchanged). Its child is <git-ignored>/odin/fc-remote.sh 914897d44b4a284cf10baf7db931a52e6065e2349e89c6c3154dd1b50df0037d,
which the orchestrator re-cleared after two one-line changes since d22482d9: line 30's
`grep -qw` became `grep -w … >/dev/null` (rr-odin-pipe-1, the EPIPE fault), and a df floor
line after the /dev/kvm check STOPs when ~/fleet has under 20 GiB free. The run command is
`MODE=cited HEAD_SHA=eba288d094a3630e2dbe72547732f6da6e8c13ea GUEST_SHA=75ee9d143b8f550c3f154544dc747bb8dc452ed9cf43baa3f2f74f4b6ab6b3d5 DEADLINE_MIN=90 <git-ignored>/odin/fc-odin-run.sh`,
run on the orchestrator's fresh run line only (operator words ow 1592). Guest archive
<git-ignored>/odin/guest/proxenos-firecracker-guest.tar.zst 75ee9d14… (CI run 48381210947 at e487c2cf;
the PR changes no guest input). Filter, every run: `test(/(^|::)live_boot_handshake_exec_and_mac_stack$/)`.
Env on odin: PROXENOS_REQUIRE_LIVE_SANDBOX=1, PROXENOS_LIVE_FIRECRACKER_TESTS=1, the three artifact
paths set; PROXENOS_LIVE_INTERNET_TESTS unset.

Spliced file: crates/proxenos-sandbox/tests/integration/firecracker.rs, unchanged by D1. Its
unspliced sha256 at eba288d0 (worktree file and `git show HEAD:<file>`) is
e39f3e6f66c04b4c2c46c755619ddf6d676aebdc7ecb041088a603dd6684369f. The spliced hashes below were
re-measured at eba288d0 at 18:05:36 PST (apply, check as made, hash, reverse, restored ok):
<git-ignored>/freeze/s-remeasure-eba288d0.txt bac47062a9c2bd9c5bca2b54406c24e3865d560524f56d52607727ca69082f37.
They equal the d22482d9 values.

Rule-74 tie, per run (odin's meta.json has no head or dirty field):
1. Immediately before its rsync (the Form 1 sync), the driver logs `HEAD: eba288d0…` and an
   empty `git status --porcelain`. Cited mode refuses to start otherwise, and also unless
   HEAD's blob of the spliced file equals the worktree's (e39f3e6f…).
2. On odin, before each splice, the file's sha256 equals e39f3e6f… (the head's blob); after
   `git apply` it equals the spliced sha256 below; after `git apply -R` it equals e39f3e6f…
   again ("restored: unspliced hash"). Any mismatch is a STOP in fc-remote.sh.
3. Nothing else syncs or edits ~/fleet/proxenos-fc-selfskip between that sync and the last run.
The stated gap: the tie covers the spliced file, not the whole tree.

| Id | Patch sha256 | Spliced file sha256 (after apply) | Predicted verdict | Predicted row |
|---|---|---|---|---|
| control | none | e39f3e6f… (unspliced) | VIOLATED (discriminate: the pin passes unspliced), 1 run, 1 passed, 0 failed | no panic; the live test boots and passes |
| S1 vmm-missing | e1cb92f3e94059519f414deef92d4315f6d0e3bce91a7891495209df0d095a02 | 645ffa37f7a835fa48e8f46c06d964c6081f48f46f2c556a507851f982e5c18b | MET, 1 run, 0 passed, 1 failed | panic at firecracker.rs:508:18 "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but the Firecracker live fixture could not be built: PROXENOS_FIRECRACKER_BINARY = /nonexistent/fc-splice/firecracker does not exist" |
| S2 kernel-missing | 885952f45f44b6a3a36cece5f8ce9f9781d957e028ae180aa53f9341990b019a | 0ed5c35255638e29084ea4017cb8467cd9806cd589857ed2703c484071b443e4 | MET, 1/0/1 | panic at :509:24 "… PROXENOS_FIRECRACKER_GUEST_KERNEL = /nonexistent/fc-splice/vmlinux does not exist" |
| S3 rootdisk-missing | 80da8357351bf0e967729b7d1cf7c87cfabe724eeb190ec9e0d62e128d081a4c | 5244675100368097a45dde29f2e8c28f48252e6eec634e8d41947819b63df97d | MET, 1/0/1 | panic at :510:26 "… PROXENOS_FIRECRACKER_GUEST_ROOTDISK = /nonexistent/fc-splice/rootdisk.ext4 does not exist" |
| S4 kernel-var-unset | d794565af97efcabd8617066c5f876e41b1f0109858a888b69403d0969630ec1 | 0b69712282981a86e3bd9ae60401691cbada8ccc061dafac79a1335971f58b4b | MET, 1/0/1 | panic at :508:24 "… PROXENOS_FIRECRACKER_GUEST_KERNEL_SPLICED_UNSET is unset" |

The panic text and line numbers are read from each run's stderr.log in the copied store. They
are the ones the uncited d22482d9 odin runs showed for the same unchanged file
(20261210-012342Z-2131910-000000 … -012350Z-2133619-000000; now uncited history). There is no
uncited odin pre-run at eba288d0: the spliced file, the patches and their spliced hashes are
byte-identical to d22482d9's. The child's "REQUIRE-switch failures: N" line is not used, as
before.

## Half 2: mac-dev, G1-G10 + C1 + control (panoptest `ci-gate-table`; platform-neutral)

Driver: <git-ignored>/freeze/local-batch.sh ff56a6c38189c5b4edda81c188cfa2f8e5a23231a9453243670020097c9e6f7a
(unchanged), run inside `macdev-lock-v2.sh --class shared` as
`MODE=cited HEAD_SHA=eba288d094a3630e2dbe72547732f6da6e8c13ea OUT=<git-ignored>/freeze/local-cited-eba288d0.txt zsh <git-ignored>/freeze/local-batch.sh`.
Each run's meta.json records head and dirty: each splice run must read head eba288d0… with
dirty true (by its patch), and the control dirty false.

Spliced file: .github/workflows/ci.yml. Unspliced sha256 at eba288d0 (worktree and HEAD's blob):
d2ea163c6e4ec04d71df745f4fbee6e9d68564f9c9fe4398dc2c562fa992fcad. Gate table
scripts/ci-gate-table.py a53a461e4a18ee2252e31297a11dea2a2c5ceb59d2e0b8aa0c61602a39e1504c
(git object ece42b06…, the same as at d22482d9).

Re-cut (<git-ignored>/freeze/recut-eba288d0.txt 0689abc359866e0fd0811caaf9ed2bdf38253614697693cb29b52ba417bce44b):
each d22482d9 patch applied at eba288d0, and `git diff` was taken and reversed. Apart from the
index line, each new patch is byte-identical to the old one: the same hunk headers and the same
-/+ lines. The old patches are in <git-ignored>/history-d22482d9/splices/.

| Id | Patch sha256 | Spliced ci.yml sha256 | Predicted verdict | Predicted rows |
|---|---|---|---|---|
| G1 fc-env-dropped | 2b15a7afec0086352c22d7a84aa0f196e476279cd87b5cc999805d8798d2503d | eced0d7b72544077fe084419c7ce57780a065baad2afa4f737a71979d69f7596 | VIOLATED | FAIL exactly linux-fc-live-step-exact; PASS 592 |
| G2 kvm-exit0 | f7af5fe9ff9c11208ed334ff9fb6ff290c1667aa0160114ec01caea1eb832005 | 3ee0f23d1b214d20a27883cc7cc617ea04834682e5d6c519a29bab2914e1b54b | VIOLATED | the same |
| G3 fc-live-if-never | 6e311b4d9a8d3f3164dd15429f7109a2dd644b6862e9a9d0f26280be0e319b83 | c138a9d337b6e84c18b641166d5a882357ecd5bab2901f6a36ab4b2435f9b24e | VIOLATED | the same |
| G4 fc-guest-arm-eq | 72b1d7d36550df89f6fcef899eaebcab7a94fc5fe97b976a6e301e8d06f7096f | 88252eb40bf1c6625362df033dcb0b4ea7682b6f590153c5f9f268f6d5174156 | VIOLATED | the same |
| G5 fc-continue-on-error | bdbdf939a954341eed42ae9f33fc7d771750f267e511e381fec4f07eb0f4a2e2 | 95c1a3c9531694f3f01c261839487e19890bab2a3116fe2e2af7122563cc57b9 | VIOLATED | the same |
| G6 fc-nextest-or-true | 69c287e588216be23d644a96b9cf5cf090fc4d0b926d45d5558560e841f39ce4 | 79062a324087a543b33cc0bfebccc428afd6963d2f08c16729b8f3d1242b532b | VIOLATED | the same |
| G7 fc-second-exit0 | c83aa691edcfa879fad7cb38eefe2bfecba12120b9a4914aa687ff484ef08c3d | 7bbc0a31b4de3bd66ad3b4f34082ed00f8714fd8ecf4a9c0049aa1d50456bf36 | VIOLATED | the same |
| G8 fc-bare-exit | bdfe586ff20faec28ce9d4644cd74def4f66adb0d15bc2141faa6d7f9d089bf2 | c2e80eaaf2c2600924c0521de9e77e0877ac77a1f2dff70cd05ee21267842aeb | VIOLATED | the same |
| G9 fc-arms-swapped | a25468672a0ce9880407c028035b058de7feeb15a727e7691a147db8cb1071ac | 1e00bdff77e593310effee2937451c37d7eb37eabb7de779cae7d1846539454c | VIOLATED | the same |
| G10 fc-comment-expression | 2798b4dbecda9b6e7f3e430c15c93bf4aab902b4323e69ee2bcfdbd427b06e9c | aba7686b42b00674bfc6224500c8e10cfae455db4fbabd90206262370cb3969d | VIOLATED | the same; the row's detail ends with "comment with an expression: …" |
| C1 fc-comment-only | a0812799ef9f0f16cece5022c3445fd6d8bcf7e38edaaae62e357c461c9852b6 | 833095e0bed5fe8c8b55645b5ef528f7f7d9799fc93d358a4f6a6d3a0b20cee4 | MET | no FAIL row; PASS 593 |
| control (unspliced) | none | d2ea163c… (unspliced) | MET | no FAIL row; PASS 593 |

Uncited pre-run at eba288d0, 18:01:30-18:05:28 PST, inside the lock:
<git-ignored>/freeze/local-uncited-prerun-eba288d0.txt 5bd60c5d329ef157f3b13b5964b047de8daf5b8e53b3b322243eed623dc5b85b.
All twelve came out as predicted (runs 20261210-020130Z-88686-000000 … control
20261210-020506Z-34551-000000): G1-G10 VIOLATED, FAIL exactly linux-fc-live-step-exact, PASS 592;
C1 and control MET, PASS 593. All eleven splice runs read meta.head eba288d0… dirty=True, and
the control dirty=False. Each spliced ci.yml sha256 above is that run's, and the cited run
must log the same. The pre-run's text files overwrite nothing of d22482d9's: those were moved
into <git-ignored>/history-d22482d9/run-texts/ first.

## After the batch

The driver copies runs out of the stores into <git-ignored>/runs/, without artifacts/ (odin's via
fc-odin-run.sh, mac-dev's via local-batch.sh). The cited ids alone are then copied into
<git-ignored>/cited-920-eba288d0/ and its manifest taken there:
`cd <git-ignored>/cited-920-eba288d0 && find . -type f | sort | xargs shasum -a 256 | shasum -a 256`.
Then the ONE range at eba288d0 and the offset re-check. Results go into the T13zb close-text
block and transcripts/T13zb/ in R1, by run id and counts, and the record T13zb at R1 in R2
(rr-920-split-1).
