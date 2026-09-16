---
name: gate
description: Run the Proxenos acceptance gate (fmt, clippy, nextest, doctests, doc) with compact PASS/FAIL output.
disable-model-invocation: true
---
Run `scripts/gate.sh` from the workspace root. It prints one PASS/FAIL line per
gate and shows full output only for failures, so a green run is a few lines.

If a gate fails, summarize which one and the root cause from its output; do not
re-run the whole gate just to "verify" a green result — the script's exit code
and the `GATE: PASSED` / `GATE: FAILED` final line are authoritative. Never claim
the gate is green unless `GATE: PASSED` was printed.
