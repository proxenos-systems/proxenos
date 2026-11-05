# T13k: evidence beside the record

`verdicts.jsonl` holds one line for each of the 9 run ids T13k's close texts cite at the record's
rev, in the block's order. Each line is `{"id", "meta"}`: the run directory's `meta.json`, read
from a copy of proxenos-cf's run archive (`tools/evidence/README.md`, "Cited runs' verdicts").
Five runs ran on mac-dev and four on odin.

A home directory is shortened to `~`, and the two hosts spell theirs differently:
- the mac-dev runs hold `/Users/dustin` (in `git.common_dir`);
- the odin runs hold `/home/dustin` in `argv`, while `config_root` is the physical
  `/var/home/dustin/...`. On odin, `/home` is a symlink to `/var/home`.

So the file was written in one pass that names both homes:
`node tools/evidence/evidence.mjs verdicts --record T13k --root <this worktree> --home /Users/dustin --home /home/dustin --from <copies>/mac --from <copies>/odin`.

`--home` was added for this record (d106def1, rr-b20-record-5). The `HOME=/home/dustin` override
that T13j used cannot cover both hosts. `config_root` reads `<worktree>` on all 9 lines, the
`argv` paths read `~/...`, and the file is the tool's output, unedited.

The odin spelling itself is still owed t13/47: an odin run rooted via `/home` needs its logical
home named.
