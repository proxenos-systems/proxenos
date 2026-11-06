# T13j: evidence beside the record

`verdicts.jsonl` holds one line for each of the 17 run ids T13j's close texts cite at 836de2d7,
every one as `{"id", "meta"}`: the runs ran on odin, in the author's tree
`~/fleet/proxenos-rr-seccomp`, and each line is that run directory's `meta.json`, copied back to
mac-dev (`tools/evidence/README.md` "Cited runs' verdicts").

On odin `/home` is a symlink to `/var/home`, and each run records its tree both ways: the root as
`/var/home/dustin/fleet/proxenos-rr-seccomp` and the nextest tool-config path in `argv` under
`/home/dustin/fleet/proxenos-rr-seccomp`. `verdicts` shortens the root it reads from the run, and
for the home it uses the local one, so the `/home` spelling was left unshortened and the line
refused. The file was written with odin's home spelling as the home:
`HOME=/home/dustin node tools/evidence/evidence.mjs verdicts --record T13j --root <this worktree> --from <this worktree>/.claude/runs/odin`.
So `config_root` reads `<worktree>` (odin's `/var/home/...` root), while `argv` reads
`panoptest:~/fleet/proxenos-rr-seccomp/...`. Both name the same tree on odin. The file is the
tool's output, unedited (rr-seccomp-23).

The tool-side fix is owed t13/47: either pass `--root` as the physical path, or also shorten the
canonical spelling of `argv` paths.
