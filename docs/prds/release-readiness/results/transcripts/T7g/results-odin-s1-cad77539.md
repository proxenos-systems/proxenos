# t7/05 splice S1 ("host deadline out") on odin — results

Head `cad77539f40f22676ab385f5b345afee81c0c62a`. Classified by a non-author verifier from the
copied logs; nothing was re-run. Splice: `.claude/splices/s1.patch` replaces
`ControlHost::exec_in`'s `let deadline = if command.wall_time.is_zero() { None }
else { tokio::time::Instant::now().checked_add(command.wall_time) };`
(`crates/proxenos-sandbox/src/backend/control_host.rs` ~L591) with
`let deadline: Option<tokio::time::Instant> = None;`. It still `git apply --check`s
cleanly at the head. Both S1 logs show the build came from the spliced tree
(`~/fleet/t7-05-s1-cad77539…/`; FC log L174 `Compiling proxenos-sandbox … t7-05-s1-…`), and the
script refuses to run (exit 2) unless the spliced line is present.

What the test does (`tests/integration/exec_wall_clock.rs`): L73 runs an exec under
its 3 s wall (`sleep 1`). L82–88 `tokio::join!` the over-wall exec
(`sh -c "sleep 30; true"`, WALL = 3 s) with a sibling (`sleep 8; echo sibling-ok`,
wall 20 s). **L89 `let over = over.unwrap();`** fails when the over-wall exec returns
`Err`. Each tier's closure turns "the exec did not come back within the host cap"
into that `Err`:

- **FC:** `try_exec_with_wall` (`tests/integration/firecracker.rs` L2542–2575):
  `host_cap = wall + 10 s` = **13 s**. On timeout it returns
  `exec_in("<argv joined>") timed out after 13s (guest not responding)`.
- **Container:** `capped` (`exec_wall_clock.rs` L51–60, called from `native_linux.rs`
  L2543): `wall + 20 s` = **23 s**. On timeout it returns
  `exec_in(<argv Debug>) never returned`.

With the deadline spliced out, nothing on the host stops the exec at 3 s, so the
exec runs until the guest's `sleep 30` ends (~30 s). Both host caps (13 s and 23 s)
fire first. L89 therefore panics before the `*-EXEC-WALL:` print at L96, so neither
S1 log has that line.

## FC arm: `firecracker::live_fc_per_exec_wall_clock`

Log: `.claude/evidence-T7g/odin-s1-fc.log`

- Panic site: `crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:89:21`
- Message (verbatim):
  `called \`Result::unwrap()\` on an \`Err\` value: "exec_in(\"sh -c sleep 30; true\") timed out after 13s (guest not responding)"`
- Elapsed: `FAIL [  14.901s]`; `test result: FAILED … finished in 14.90s`.
- Green control (`.claude/evidence-T7g/odin-fc-live.log`, same head, no splice):
  `FC-EXEC-WALL: elapsed 3.001761817s at a 3s wall; deadline -> exit observed in 1.761817ms`
  then `PASS [  10.080s] (1/1) proxenos-sandbox::integration firecracker::live_fc_per_exec_wall_clock`.

**Verdict: RED-as-expected.** The panic is at L89 on the over-wall exec, and its
message is the FC closure's host-cap timeout, worded for this tier. The guest was
serving: the under-wall exec at L73 passed, and the sibling ran in the same join.
"Guest not responding" is the closure's fixed text for any 13 s timeout. It is not a
diagnosis here: the exec simply was never stopped. In the control, the same exec is
stopped and reported 1.8 ms past its 3 s deadline, well inside 13 s. Under S1 the
13 s cap fires instead. The timing agrees. The control spends ≈ 8 s in the join (the
sibling) and finishes at 10.08 s, so setup plus the under-wall exec take about 2 s.
S1's 14.90 s ≈ that ~2 s + the 13 s cap.

## Container arm: `native_linux::exec_per_exec_wall_clock`

Log: `.claude/evidence-T7g/odin-s1-container.log`

- Panic site: `crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:89:21`
- Message (verbatim):
  `called \`Result::unwrap()\` on an \`Err\` value: "exec_in([\"sh\", \"-c\", \"sleep 30; true\"]) never returned"`
- Elapsed: `FAIL [  35.402s]`; `test result: FAILED … finished in 35.40s`.
- Green control (`.claude/evidence-T7g/odin-container-live.log`):
  `CONTAINER-EXEC-WALL: elapsed 3.000996247s at a 3s wall; deadline -> exit observed in 996.247µs`
  then `PASS [  20.444s] (1/1) proxenos-sandbox::integration native_linux::exec_per_exec_wall_clock`.

**Verdict: RED-as-expected.** The panic is at L89 on the over-wall exec, and its
message is `capped`'s 23 s timeout, exactly the text the operator lines predicted.
In the control, the same exec is stopped 1.0 ms past its deadline. The timing agrees.
Control: 20.44 s, ≈ 12.4 s setup + under-wall exec, then the 8 s join. S1: 35.40 s,
≈ the same ~12.4 s + the 23 s cap. One more line follows the panic:
`proxenos-agent-entrypoint: peer closed or recv error: read length: failed to fill whole buffer`.
This is the in-sandbox entrypoint seeing its control channel close while the
panicking test unwinds. It is a consequence of the failure, not a second fault.

## The script's "RED but NOT the expected panic" verdict

`.claude/splices/odin-s1.sh` decided RED-as-expected only if **both** logs contained
`never returned`. That text belongs to `capped`, which only the container arm (and
the AVF arm) uses. The FC arm bounds its exec with its own `try_exec_with_wall`,
whose timeout text is `timed out after 13s (guest not responding)`. The operator
lines (`.claude/splices/odin-s1-lines.md`) made the same mistake: they predicted
`never returned` and "about 23 s" for both arms, where FC's cap is 13 s.

So the script's verdict is a **grep miss, not a real difference**. Both arms fail at
the same assertion (L89, the over-wall exec's `unwrap`), for the same reason: the exec
was never stopped and outran a host-side cap. Only the closure's wording and cap
length differ by tier. Neither log shows a build, create, or handshake failure, or
any other assertion. The script and its printed verdict are **left as they ran**:
history is not edited. This file is the classification of record for S1 on odin.

## Summary

| Arm | Panic | Elapsed | Control | Verdict |
|---|---|---|---|---|
| FC | `exec_wall_clock.rs:89:21` — `timed out after 13s (guest not responding)` | 14.901 s | `FC-EXEC-WALL … 1.761817ms`, PASS 10.080 s | RED-as-expected |
| Container | `exec_wall_clock.rs:89:21` — `never returned` | 35.402 s | `CONTAINER-EXEC-WALL … 996.247µs`, PASS 20.444 s | RED-as-expected |
