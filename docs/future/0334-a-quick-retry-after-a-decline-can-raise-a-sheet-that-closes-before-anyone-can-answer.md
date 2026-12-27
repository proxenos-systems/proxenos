# future/0334 — A quick retry after a decline can raise a sheet that closes before anyone can answer

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking.
> **Related:** [future/0214](0214-an-agent-learns-why-it-was-refused-only-when-its-repository-says-where-to-look.md)
> (the runs that showed it), `docs/prds/gortyn/phase-6-touch-approval.md` (the
> timeout and the wait after a decline), `docs/prds/gortyn/phase-7-yubikey-approval.md`,
> `docs/user/touch-id-approval.md`, `docs/user/yubikey-approval.md`.

## What happens

An agent asks for a signature that needs approval, and the operator declines. The
agent asks again at once. The second sheet opens later, stays for a moment and closes
by itself. Nobody can read and answer it in that time.

Seen on 2026-12-27 with a timeout of 90 s ([T13zf](../prds/release-readiness/results/T13zf-attended-runs.md),
the unscored run of Claude Code with a second model):

| UTC | What |
|---|---|
| 07:59:00.1 | the operator declines; the sandbox's line closes for 90 s |
| 07:59:02.3 | the agent's second push asks again, and its 90 s begin |
| 08:00:30.1 | the line opens, and the sheet can show |
| 08:00:32.3 | the second request's 90 s are over: `approval_timeout` |

So the sheet had at most 2.2 s. The operator saw it open and close.

## Why

Two approved rules of gortyn/phase-6 meet. A request's timeout starts when it is queued.
After `k` asks in a row without an approval, the sandbox's line stays closed for
`timeout × 2^(k−1)`. After the first decline that is exactly one timeout. A request that
is queued `n` seconds after the decline therefore has about `n` seconds left when the
line opens (`crates/proxenos-daemon/src/grants/signing/ask.rs`: `queue`, `backoff_secs`).

This path is the same for every enrolled factor. So by the code a YubiKey's PIN and touch
prompt, on macOS or Linux, is cut short in the same way. Only Touch ID was seen doing it.

## What it costs

- **The person:** a sheet that asks for a decision and gives no time for one.
- **The allowance:** the use is spent before the sheet shows and stays spent after the
  timeout. With a counted allowance each such sheet costs one use. The allowance in the
  run above was not counted.
- **The next wait:** the timed-out sheet counts as an ask without an approval, so the
  line then closes for two timeouts, here 180 s. A request queued in the first half of
  that wait ends without any sheet and spends nothing.

It opens no way to a signature: without an approval nothing is signed.

## No fix chosen

Every fix changes approved behaviour of gortyn/phase-6 (when the timeout starts, how long
the line stays closed, or when a sheet may still open), so it needs its own decision.
