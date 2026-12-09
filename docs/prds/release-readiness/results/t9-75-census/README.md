# t9-75-census

The census of tests cited in closed docs for owed item `release-readiness/t9/75`, at
`3ee931d6092be07a671947201777ae47d85cfddb`. The results and how they were made are in `census-summary.md`.

| File | What it is |
|---|---|
| `census-summary.md` | The run (head, commands, hashes), counts per class, the groups table with each group's disposition, the close-table rules, the escape table measured, and the hand sample. |
| `census.jsonl` | `evidence.mjs census` output: one line per (closed doc, cited name), with its class and pins. |
| `census-v3-time.txt` | The run's time file: the census's and the closes step's exit status, and the census's wall time. |
| `closes.jsonl` | One line per corpus doc: its close commit or `null`, and the rule that gave it. |
| `group.mjs` | Puts each changed-uncovered row of `census.jsonl` in one group; `--self-test` is panoptest suite `t975-group`. |
| `groups.jsonl` | `group.mjs` output: one line per changed-uncovered row, with its group. |
