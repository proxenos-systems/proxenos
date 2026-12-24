# owed/release-readiness/t13/217 — a working Firecracker guest lets one command hang for its whole time limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None until it is seen on a machine that is not a CI runner (operator, 2026-12-23).
> **Filed:** 2026-12-23 — mesh-door, from first tries that failed in five `linux` jobs; counted from the job logs, not reproduced

## The gap

`notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured`
(`crates/proxenos-daemon/tests/integration/ssh_e2e/notice.rs`) runs one short script
25 times in a live guest, about once a second. In five jobs of 2026-12-23 one of those runs came back with no exit code
and no output, after 7 to 16 good ones: 158494630179, 158602301858, 158874471968, 158934848182 and 158945151343. The
first tries took 45 to 58 s, the passing second tries 29 to 30 s. No job went red for it.

By reading, the command's own 30 s limit ended it. In four of the five the test's time leaves no room for a guest that
ignored the stop: the guest confirmed the command's end after a signal. So the guest worked, and the command hung.

## Bounds

- The cause is not known. In those jobs the script printed only at its end, so the logs do not name the step that hung.
- Two places are left by reading. One: `ssh-keygen` waits at the SSH-agent door; once connected, no hop on that way
  has a time limit (guest relay, vsock, the daemon's door, its upstream agent). Two: a process in the guest does not get on,
  as in owed/release-readiness/t13/129.
- Not owed/release-readiness/t13/199: there the guest never became ready. The same test also fails in that way.
- owed/release-readiness/t13/201's fork loop has the same outer shape without the agent door. One cause for both is
  possible only in the second place.
- Seen in CI only. On 2026-12-23 the same test ran in 80 guests, one after another, on a quiet Linux machine that is not
  nested: 25 samples each, no hang. That does not clear CI's machines, which are nested. `retries = 1` in
  `.config/nextest.toml` hides it.

## Candidate fix

Find the cause first. Since this item's PR such a failure prints the time the command took, whether the script had
started, and the sandbox's newest audit rows: whether the hung sample's request reached the door, and whether the
guest confirmed the stop. Read those at the next case. Until the cause is named, the 30 s, the number of samples and
the retry stay as they are.
