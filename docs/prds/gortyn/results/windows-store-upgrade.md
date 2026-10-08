# The Windows store upgrade proof on mjolnir (2026-10-08)

> **What ran:** PR #541's Windows bundle and the attested 0.29.0 bundle were
> run on mjolnir against COPIES of three real stores:
> - the pre-R39 m74 store (LF checksums, owner keyed `"0"`);
> - `state.m74-copy` (CRLF checksums, owner `"0"`);
> - the live seat's store (CRLF checksums, owner keyed by the account SID).
>
> The originals were never written. The seat was stopped for the window
> (05:43:55-05:44:29 UTC) and restarted on epoch 29 with 5 members.
>
> **Transcript:** `transcripts/windows-store-upgrade-mjolnir.txt`.
>
> **Short answer.**
> - **Defect B is fixed.** The hosted Windows runner now embeds LF
>   checksums only (the 0.29.0 bundle embedded CRLF only).
>   - A CRLF-stamped store opens under the PR bundle and is healed once,
>     with one WARN.
>   - An LF-stamped store opens untouched.
>   - A healed store is refused by 0.29.0, the documented one-way cost.
>   - The documented by-hand reverse below makes 0.29.0 open it again.
> - **Defect A's refusal is honest.** The pre-R39 owner keyed `"0"` is
>   refused `unauthenticated`, not `internal`. The WARN names the stored
>   `{"uid_or_sid":"0"}` beside the presented SID.
>
> This record completes `future/0132`'s resolution (remedy 1) on real
> Windows.

## Setup

| Item | Value |
|---|---|
| Seat | mjolnir (Windows, x86_64-pc-windows-msvc); task `proxenos-seat` (Interactive, at logon); operator at the console; driven from mac-dev over SSH |
| Tree | `555aab76` (PR #541, merged as `b68cb1fe`). windows, macos and the other PR lanes were green at collection. linux was queued then and passed before the merge. linux-app-build was skipped by the operator (its first run on a cold hosted runner). |
| PR bundle | branch-bundles run 37728450364, `proxd-windows-x86_64-555aab7.tar.zst` sha256 `c66525f2...`; `proxd.exe` `544fd47e...` |
| 0.29.0 bundle | the seat's own `bin\`, manifest `b85462d5`; `proxd.exe` `4c3b38ca...` |
| Copies | `robocopy /E /COPY:DAT /XD mesh /XF daemon.lock`; `[mesh]` and `[grants]` removed from each copy's `config.toml`; `state.db` sha256 equal on source and copy |
| proxd | `--state-dir <copy> --backend memory`, `NO_COLOR=1`; calls by the bundle's `proxenos-test-client` (`get-identity`, `backend list`) |

## Legs

| Leg | Store copy | Bundle | Observed |
|---|---|---|---|
| L0 | m74 (LF v1-6, owner `"0"`) | 0.29.0 | refused: `migration 1 was previously applied but has been modified`. This is the pre-fix symptom. |
| L1 | m74 | PR | opens with no heal; v7 applied with an LF stamp; chain verified (311). Both calls are refused `unauthenticated`, with the WARN naming stored `"0"` and the presented SID. |
| L1b | m74 | PR, restart | no heal; chain verified (312); the same honest refusal |
| L2 | `state.m74-copy` (CRLF v1-7, owner `"0"`) | PR | heal WARN `versions=[1..7]`; v1-7 now LF; chain verified (317); the honest refusal |
| L3 | live store (CRLF v1-7, the account's owner) | PR | heal WARN `versions=[1..7]`; v1-7 now LF; chain verified (179); `get-identity` answers `MJOLNIR\Dustin`; `backend list` answers the seat's llama.cpp backend |
| L3b | live store | PR, restart | no heal WARN; chain verified (213); both calls answer |
| L3c | live store, healed | 0.29.0 | refused: `migration 1 ... modified`. This is the one-way cost. |
| L3d | live store | by-hand reverse | 7 rows rewritten LF to CRLF |
| L3e | live store, reversed | 0.29.0 | opens; chain verified (247); both calls answer |

## Embedded checksums

`wsu-binscan.py` searched each `proxd.exe` for the 48-byte SHA-384 of every migration in its LF and CRLF forms. The forms were derived on mac-dev from the committed bytes.
- The 0.29.0 binary embeds the CRLF form of v1-7 and none of the LF forms.
- The PR binary embeds the LF form and none of the CRLF forms.

So the `*.sql text eol=lf` attribute changed what the hosted Windows runner embeds. `crlf_checksum` computes exactly the values the pre-fix bundles stamped.

## Rolling a healed store back to a pre-fix Windows bundle (by hand)

Stop proxd on the store, then run the following against its `state.db` (sqlite3, or any SQLite client). It rewrites a version only if the row still holds the LF checksum. L3d/L3e ran exactly this.

```sql
UPDATE _sqlx_migrations SET checksum = X'e4b5c8f07b61ffd980224dc88ac03cfa73f8ccf5d663d83d013ad15dcb0b748db7613d00959f7cac682d88bf1caad67b'
  WHERE version = 1 AND checksum = X'5e6ed0c12e36bfebbd8ab75ec302cbd82ac6389d5735c751dcaf92572078acd2e8461d92130c35bb56084caec064defc';
UPDATE _sqlx_migrations SET checksum = X'66dd3a56af40be7166b20e79c3def703993882978b190ed1a5a035cca1e982d1bbf3c490b9143751098d3f63916316da'
  WHERE version = 2 AND checksum = X'a4b183ddeeb098e8ab0cd7d2bb8815ce7869cc1af8710bb7310b4be31a1f6d75f1d1ff811fd6dcad81024dd23c2c549d';
UPDATE _sqlx_migrations SET checksum = X'9ef61208a9d270a9f9aef05f1e08cc6da9807446ee9b0169ea78abeea359e84c46d5db81e38afa1b9b2d075ff13e5121'
  WHERE version = 3 AND checksum = X'4da7c6bdec50714c23b6ecccaff217436a8e8fd4236592df04cb52d96c92ef29e55b14c0f26e1c8f8c750617aa73ee46';
UPDATE _sqlx_migrations SET checksum = X'752dd7eefc50cbf359d3886ba2a1d193c6e44096bc5433df8927906d64c391a7b4dbe846be98e093f34a1ecde3a58b62'
  WHERE version = 4 AND checksum = X'74f2fffe95b1e284d6df53eec8de9bd4342ebb358554614bbc1c42602d5bea017c3159c1f295d5066132566a9a71a0cf';
UPDATE _sqlx_migrations SET checksum = X'df4af324e504dc9fd02a5967256c8a88040cf4ed26aabbbee133a43ad0bce002775d5f91268e8e4a81fa3f47bc443024'
  WHERE version = 5 AND checksum = X'5c261b03a92d3e01738da489c78d282df7a21ee3940a984862d06da6eadfd50c93033aa25ab136e86ffa26c18b99f046';
UPDATE _sqlx_migrations SET checksum = X'e2c2d5787d222634e6a899a76fbb896f00b8650f5025dfa10ed43ba15f61cdfec89e9a4fc34ed9fe869c06ec9e1c2361'
  WHERE version = 6 AND checksum = X'a9292c9ceaddee7790815ce937ce7bf057805d1af1e45a3a0df0c68723e595beb42b91d4afea1e80ad882c89f1c0e4f3';
UPDATE _sqlx_migrations SET checksum = X'225dbf3246bc78f7c5aa1932ee812d729153a010a7f5922d0c08e32f15d66433d1e659a0a0e54ae9a30b4272e2afa066'
  WHERE version = 7 AND checksum = X'1377be0ac1a4ff1b6cde909a605fd3d869379027b0f441db43cd65463a959e271e18c1e26a18ce918ab909364fe179c0';
```

## Notes
- `exited before ready, code=` prints an empty exit code: the script read `ExitCode` before the process handle settled. The refusal is the logged error that follows it.
- The `failed to read named-pipe client pid` WARN in the seat's log at the window's end is the script's own `Test-Path \\.\pipe\proxenos` probe (it opens the pipe without sending), not a client.
