T13zd transcripts: owed/release-readiness/t13/151, PR #929, final head
69d76a047e3c94ff2f7b51d7a31ff169e21be65b. The close-text block in
docs/prds/release-readiness/README.md cites these files.

Copied unchanged (each file's sha256 equals its source's):
  splices/*.patch             the 13 splice patches the cited batch applied
                              (t155p1-session-held twice, once per pin)
  run-cited-final.log         the cited batch's log
  avf-items-v6.txt            the macOS leg's 31 items, built in bash

Copied with changes. Only the lines named are changed, and only by these
replacements: the worktree's absolute path to <worktree>; the home
directory to <home>; the run's scratch directory to <scratch>; a
sandbox id (a uuid) after sid= to <sid>; the driver's fixed uuid
constant to <pinned-uuid>. Every other byte equals the source's.
  prediction-69d76a04.md  the frozen prediction sheet (rr-929-freeze-1)
                          source b21672d0390a64da6f2955a071cff5bcc40042c596019aba66d3c6edf04e787c
                          lines 85 and 86: <scratch>
  driver-final-v6.sh.txt  the live-leg driver v6 (rr-929-driver-v6-freeze-1)
                          source 9e10654947695dd0001af6bae508c5bf8296611a5db23060f322f1783300bc87
                          line 40: <pinned-uuid>
  run-cited-final.sh.txt  source a25bf3678c5fef2dee78034f6ac035ea27b55949321734a775eb76bcf5076519
                          line 5: <worktree>; line 6: <scratch>
  build-final.sh.txt      source 248098b23b04e104c8d3f15df63fd128283b459222305879e61d0722a6804e68
                          line 5: <worktree>; line 6: <scratch>
  avf-summary.txt         source 54e622239d8a7f8890933d648cba3c2691e136a071b128da2e925149ff7b26a0
                          line 7: <home>; lines 10 and 11: <worktree> and <scratch>;
                          lines 14 to 44: <sid>
  avf-a1-check.txt        source 713867f39a434f55cae0e84ce1a9d3ae54f09cdb29a001bd80b74f11c0a10d9c
                          line 3: <worktree>

The odin legs' files (Firecracker on driver v6, the Linux container tier
on driver v5) stay on odin; the block gives their sha256 values as the
orchestrator read them (relayed).
