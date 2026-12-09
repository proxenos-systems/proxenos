# T1-07 — the proofs for owed t1/07's shell fixes (items 4, 5 and 6)

Measured 2026-11-09 (PST) on mac-dev in a release-readiness builder session, first at the
heads the fixes were committed at, then re-run at `95a9c302` (#830's head
after its beta-2 merge, the rig and runbook text unchanged since), where every
output below was byte-identical to the first run. The operator accepted this
hand harness as the proof for the rig fixes (rr-t1-07-1): no panoptest suite
covers `tools/reroot`. Neither harness touches a seat, the network or fsn1;
each writes only to a fresh `mktemp -d` directory, left for inspection.

## Items 5 and 6: the loopback rehearsal rig

`rig-harness.sh <rig>` extracts the rig's own lines verbatim (the
`not_same_file()` line, and the A_VOUCHER* resolution block from its first
line to the line assigning `A_VOUCHER2`; a missing extraction is an
`INSTRUMENT` exit 3, never a pass) and runs them on fixtures.

```sh
R=tools/reroot/rehearse-loopback.sh; T=docs/prds/release-readiness/results/transcripts/T1-07
$T/rig-harness.sh "$PWD/$R"                        # rig-fixed.out: GREEN, 9 ok
git apply $T/splice-5.patch && $T/rig-harness.sh "$PWD/$R"; git apply -R $T/splice-5.patch
git apply $T/splice-6.patch && $T/rig-harness.sh "$PWD/$R"; git apply -R $T/splice-6.patch
```

- `rig-fixed.out`: the fix (`650161f2`), exit 0, 9/9 ok.
- `splice-5.patch` restores the old lines (8a's glob `cp` and 8b's
  `find … | head -n 1`); `rig-splice-5.out`: exit 1, RED on 3: no voucher,
  two vouchers and one empty voucher are no longer refused.
- `splice-6.patch` restores the old `not_same_file() { ! cmp -s "$1" "$2"; }`;
  `rig-splice-6.out`: exit 1, RED on 2: a missing reference passes, with the
  target present or absent.

Each splice was reverted with `git apply -R` and the rig checked byte-equal
afterwards.

## Item 4: runbook §3.6's paths read

`s36-harness.sh <runbook> <bash|zsh>` extracts §3.6's C-and-paths block
verbatim from the runbook given, fills in `<fsn1>` as the operator does (left
as is, the shell reads it as a redirect), puts a stand-in `ssh` on PATH (it
runs the remote command locally, or exits 255 for the ssh-failure row), plants
a STALE two-line record first, and prints one line per case: the chain's exit
status, whether `REFUSED` was printed, the record left under the record's
name, the `.new` file, and whether the stale record was renamed. The
`mvfail` row makes the evidence directory read-only.

```sh
T=docs/prds/release-readiness/results/transcripts/T1-07
for s in bash zsh; do $T/s36-harness.sh "$PWD/docs/prds/release-readiness/reroot-runbook.md" $s; done
git show e6424210:docs/prds/release-readiness/reroot-runbook.md > /some/scratch/runbook-e6424210.md
for s in bash zsh; do $T/s36-harness.sh /some/scratch/runbook-e6424210.md $s; done
```

- `s36-fixed.out`: the text committed in `d29dd886`, both shells
  identical: a good C exits 0 with a fresh two-line record and the stale one
  renamed; a bad or empty C, a failed ssh, and zero, one or three matched
  lines each exit 1 with `REFUSED` and no record; a failed rename exits 1
  with `REFUSED` and the stale record in place.
- `s36-control-e6424210.out`: the text before the fix, which never prints
  `REFUSED`: a bad or empty C leaves the stale record; a failed ssh and zero
  lines leave a 0-line record; one and three lines leave 1- and 3-line
  records with exit 0. Its `mvfail` row means nothing (that text has no
  rename).

## The full rehearsal

Not recorded here: `tools/reroot/rehearse-loopback.sh` ran at `650161f2`
(tree `826593f9`) on mac-dev under fleet-lock, inside the coordinator's lock
grant, 2026-11-09 13:45:03–13:45:36 PST: exit 0, PASS, steps 1–11, 39 OK
lines. Its log names the machine's temporary paths and stays with the session.
