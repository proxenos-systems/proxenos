# tools/gortyn-m54 — the M5.4 instrument (gortyn/5.4)

The validator for the gortyn/phase-5 close on the real fleet (P5-11's two
live legs, and P5-7's clause-2 measurement of `remote-gate`'s concurrent
`.mesh` streams). The legs were collected by hand-run drivers whose raw
records are committed under `docs/prds/gortyn/results/transcripts/M5.4-*`;
this tool COLLECTS nothing. It re-derives every case from those transcripts,
and `tools/evidence` indexes the PRD close texts into the record's
`criteria[]` (the referenced-record split, as `tools/gortyn-m46`).

```
node tools/gortyn-m54/validate-m54-evidence.mjs --assemble --rev <sha>   # checks + the derivation keys, for the stub
node tools/gortyn-m54/validate-m54-evidence.mjs                          # re-derive and compare with results/M5.4.jsonl
node tools/gortyn-m54/validate-m54-evidence.mjs --self-test              # the baseline passes; each escape mutation goes red
```

Zero-dependency ESM, node ≥ 18 and `git`. It reads the repository's own
history (the manifest check hashes every blob at `7d72e465`, and the pin
diffs `7d72e465` against the record's rev), so a shallow clone is an
instrument gap (exit 2), never a pass. The self-test's pin case runs in a
throwaway repository with every `GIT_*` variable cleared.

## What it reads, and how it joins

- **The harvests** (`M5.4-harvest-<seat>.jsonl`): one contiguous audit page
  per seat, starting right after the leg-A bookmark. A gap would make every
  absence claim unprovable, so contiguity is checked first.
- **The drivers' records** (`M5.4-{a,b}-run-<run>.json`): each exec step
  binds to its exec rows by `argv_hash`, which is sha256 of the argv joined
  by NUL. A CONNECT belongs to the step whose exec window, on the dialer's
  own chain, contains it.
- **A CONNECT's rows** join by `event_id`.
- **The dialer's flow row** (`ssh.stream_closed`, `direction = dialed`)
  joins its complete CONNECT by the sandbox and the byte counts, after its
  close and before the next CONNECT attempted after that close. The flow
  pump can land after the exec completion; the evidence must still separate
  it from a later login. Every served case, including the alias and the
  after-release login, requires this sandbox-attributed flow.
- **The target's served flow rows** are associated by byte counts,
  monotonically in the target's sequence order. For each repeated-byte
  group, the source and target close counts must match; a competing host-door
  flow with those counts refuses the association. Identical-byte sandbox
  streams (the four cap holds, for example) are distinct count claims, not
  uniquely identified cross-seat pairs. These conservative checks can reject
  a harvest with ambiguous or delayed traffic; they never use another
  machine's clock to repair it.
- **Clocks are never compared across machines.** The guest runs about 0.48 s
  ahead of its host. The one wall-clock difference taken is leg B's armed
  window, and both ends of it are on odin-dev's clock.
- **The target's admissions are CLAIMED, not paired.** A target attributes a
  stream by device only, by design. So the validator proves that each
  matched served close has an unclaimed `ssh-admission` `grant.allowed` for
  its dialer before it (it takes the latest one), and that every claimed
  admission names the renewal the installed set binds for that
  (target, dialer). The per-stream `admission` it prints is that claim.
  - For the cap's four holds, the claims come out in reverse order.
  - For the 175 s gate stream, the claim may be a host-door stream's
    admission; the host door and the sandbox share one record by design.
- **The installed set** comes from `M5-ops-sidecar.json`'s `leg_block`: the
  signing and admission records, and the renewals. A sign's binding is
  judged against its record: destination, user and key.

## The escape table

Each row names a way the record could stay green while the mechanism was
broken, the check that closes it, and the original mutation `--self-test`
applies. The Codex review added variants below. Rows 1–8 are the S4b kickoff's. Rows 9 and 10 close
gortyn/5.2–5.3's record mistakes mechanically.

| # | Escape (green while broken) | Check | Mutation |
|---|---|---|---|
| 1 | unpinned refused for another reason | `unpinned.refused_as_unpinned`: the reason is `mesh_seat_unpinned`; a2's recipe declares fulla; the create-time WARN names fulla and a2; the plumbing line says `pins=0`; the guest's known_hosts has 0 fulla lines | the reason set to `destination_not_in_policy` |
| 2 | the 5th refused because 1–4 died | `cap.fifth_refused_while_four_held`: all 4 allowed BEFORE the 5th's `attempted`, with no close before its denial; the 5th is `mesh_stream_limit`; the guest held 4 before and after | hold 1's close moved before the 5th |
| 3 | the allowed login reached odin another way | `allowed.reached_through_the_branch`: the dialer's flow row carries the sandbox; the target's admission names `ssh-odin-dev-from-mac-dev-incl-sandboxes-3`; flow rows on both seats; the signing `grant.allowed{ssh-signing-mac-dev-odin-dev-1}` with the binding satisfied | the flow row's `actor_sandbox` nulled |
| 4 | the ungranted user refused by sshd, not the door | `ungranted_user.refused_by_the_door`: the host control's PK_OK, AND `grant.denied{no_matching_grant}` inside the sandbox's stream, AND the guest's "Server accepts key" before "agent refused operation" | the host control's PK_OK line removed |
| 5 | `root@` "no sign" because the stream never reached admission | `root.reached_admission_without_a_sign`: the target's admission and close exist, AND no dialer `grant.*` and no sign request fall in root's stream | a `grant.denied` injected into root's stream |
| 6 | the pre-arm refused for another reason | `prearm.refused_on_posture_before_any_mint`: `bad_request` naming `off`; the posture `off` from 31538 to the armed row; nothing launched before the arm; every session in the pre-arm window issued exactly the standing 7, by byte-length fingerprint against the sessions outside the window | an 8th `capability.issued` in the launch's session |
| 7 | the pin restore silently wrong | `unpinned.pins_restored_byte_identical`: sha before == after, the aside file differs, and it had 0 fulla lines | the restored sha altered |
| 8 | the peak computed from a summary, not the audit | the peak is swept from AUDIT `allowed`→`closed` pairs; `clause2.transcript_peak_agrees` cross-checks `M5.4-a-a1g-concurrency.txt` and `-net-rows.json` against it | two streams made to overlap in the audit: the peak must read 2, and the cross-check must go red |
| 9 | DEFERRED read from a gate log | `remote_linux.record_cites_the_measurement`: the record's `gates_local.remote_linux` states the counts this tool derives from the committed `--success-output immediate` log | the record's prose replaced with a gate-log "zero DEFERRED" |
| 10 | a code change after the legs | `pin.no_code_change_after_the_legs`: `git diff` from `7d72e465` to the rev is empty over `crates app Cargo.lock Cargo.toml assets`, and the `proto/` hunk is comment lines only | a proto field added, in a throwaway repo |

Review variants also require red checks for: a fourth allow after the fifth
attempt or a fifth denial before its attempt (2); a later equal-byte dialer flow, an unattributed after-release
or alias flow, competing equal-byte host traffic, and a missing member of a
repeated-byte target group (3); a changed standing-set size on BOTH sides of
the pre-arm comparison (6); a missing allow in the measured peak (8); and
`//` inside a proto string literal (10). A separate positive control makes
both summaries agree with an audit peak of 2: all checks pass, but the peak
alone still yields FINDINGS, even without the failed alias.

The drivers' success/destroy flags are sanity checks, not case evidence.
The case verdicts also require the raw outputs and audit rows. The cap's
five target admissions are an aggregate cross-check; their lack of stream
identity means the count alone cannot prove which CONNECT each admitted.

## Deviations from the kickoff's wording, and why

- **Row 6 cannot "decode the kinds".** A harvest carries `capability.*`
  payloads as `raw_payload_bytes`, a length only. The check uses the count
  (the invariant's fresh-owner 7), a byte-length fingerprint, and the
  absence of any launch.
- **Row 8's "mirror".** The `network_connections` mirror table was never
  collected, and `M5.4-a-a1g-net-rows.json` holds AUDIT rows. The peak comes
  from the harvest, and both committed summaries are cross-checked against
  it.
- **Row 10 is not literally "empty".** P5-10 lands a comment-only mirror
  edit in `proto/ipc.proto` in the same change (the S4b plan's R3). The
  check allows comment lines there and nothing else.

## The verdict

Three-valued, per the S4b kickoff's Q14:
- **FAIL:** a case check failed (an expected refusal allowed, or an allowed
  login not established).
- **FINDINGS:** the live peak is above 1, or a recorded-only read failed.
  `RECORDED_READ_FAILURE_IS_FINDING` is R1, the operator's ruling, kept as
  data.
- **PASS:** otherwise.

**UNDETERMINED** means an evidence check failed, so the transcripts do not
support a verdict at all.
