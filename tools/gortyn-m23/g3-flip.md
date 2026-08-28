# G3 — the network flip under a live fleet-SSH session (2.4 operator steps)

gortyn/2.3 built the instrument (`rtt-probe.mjs`); **the run is 2.4's**
(P2-15..17: the seq-2 admission grant, the tethered pair, the real
transcripts). Nothing here runs at 2.3 close — the JSONL records
`G3.flip_stall` as `status: deferred, gate: "2.4"` until this procedure
has been executed and its files committed.

## The gate

PRD `docs/prds/gortyn/phase-2-ssh-stream-bridge.md` §Increments and gates,
G3: a live `ssh` session through the ProxyCommand SURVIVES a network flip
on the dialing seat (Wi-Fi ↔ cellular tether, or a forced direct→relay
migration) and the keystroke path stalls for at most `[target 5 s]`. The
number is bracketed on purpose — this run produces the first measurement;
the bracket is finalized at the 2.4 close, never asserted by a test.

## Topology (the byzantion/1 M1.4 precedent)

- **Target:** `odin-dev` (Fedora, LAN, `serve_ssh = true`, loopback-only
  sshd after the P2-16 flip).
- **Dialer:** `mac-dev` (thor) tethered to the iPhone's Personal Hotspot —
  the CGNAT leg. Wi-Fi to the LAN is the "before"/"after" interface for a
  tether flip; the hotspot is the "during".
- **Relay:** fsn1 (`relay: managed` in the summary — the probe never
  records a relay URL).
- **The M1.4 rule:** the Mac's `proxd` never runs with the homelab
  WireGuard tunnel up during a measured window — the tunnel is a LAN route
  that masks the CGNAT leg entirely. Check before EVERY run:
  `wg show` (or the tunnel app) must report no active tunnel.

## Prerequisites (2.4, all)

1. The **epoch-20 ceremony** (P2-15) has run: every cert re-minted past
   the epoch-19 expiry **`2026-09-17T23:49:32Z`**, and fulla enrolled. A 2.4
   prerequisite, not part of this procedure. (An earlier draft of this file
   said 2026-09-09 — that was epoch 18's `not_after`, stale since the
   epoch-19 re-mint. Read the current value off tag 98 rather than any doc:
   `proxenos-test-client --state-dir <dir> fleet status` → `members[].not_after`.)
2. The seq-2 grant set admitting `mac-dev` to `odin-dev:ssh` is installed
   on odin-dev (P2-15); `proxenos-ssh --state-dir ~/.proxenos/selfhost/state
   enable` has been run on the Mac and the include resolves (`ssh -G
   <uuid>.mesh | grep -i proxycommand`). A seat that ran `enable` before
   gortyn/2.4 carries an include WITHOUT the flags, so its content differs
   from the current golden and `enable` bails "exists with different
   content"; add `--force` there. A forced regenerate now NAMES a daemon-flag
   change on stderr — read that line: a bare `enable --force` would rewrite
   the hooks to the DEFAULT state dir. **The `--state-dir` is not optional
   on a selfhost seat**: without it `enable` writes hook lines that resolve
   the daemon at `proxenos_store::default_state_dir()`, and every dial
   refuses `unavailable` (gortyn/2.4 C2 made `enable` carry the flags it was
   invoked with into both hook lines).
3. `node tools/gortyn-m23/rtt-probe.mjs --self-test` prints
   `rtt-probe self-test OK` on the Mac (the instrument's own stall
   detector, proved before it is pointed at the fleet).
4. A warm-up session: `ssh -F <cfg> odin-dev true` succeeds, and
   `proxenos-ssh known-hosts <uuid>.mesh` shows the pin.

## The run (one per flip mechanism)

```sh
out=docs/prds/gortyn/results/transcripts
node tools/gortyn-m23/rtt-probe.mjs \
  --cmd 'ssh -F <cfg> odin-dev cat' \
  --interval 100 --duration 180 \
  --out    "$out/M2.4-g3-<mechanism>-samples.jsonl" \
  --phases "$out/M2.4-g3-<mechanism>-phases.jsonl" \
  --flip-cmd    '<flip command>'    --flip-at    60 \
  --restore-cmd '<restore command>' --restore-at 120 \
  --relay managed \
  | tee "$out/M2.4-g3-<mechanism>.json"
```

10 keystrokes/s for 180 s: 60 s of baseline, the flip at 60 s, 60 s
through the flipped network, the restore at 120 s, 60 s back. The probe
EXECUTES the flip and the restore and stamps both on the wall and monotonic
clocks. A `<action>-start` mark precedes each command; the canonical `flip` or
`restore` mark is written when the command EXITS successfully. The summary's
`max_inter_echo_gap_ms` is the stall;
`first_echo_after_flip_ms` the recovery; `survived` the gate's yes/no.

**The flip command must block until the effect is observable.** The `flip`
mark is the command's exit, not the network's: `networksetup`, `nmcli` and
`ip link` return before the interface is actually down, and a mark stamped
early makes `first_echo_after_flip_ms` read LOW — a wrong number in the
gate's favour. Every flip command below therefore polls for its own effect
before exiting, and the M2.4 row records the verification text used. A
flip whose verification cannot be written is not a measurement.
Each invocation replaces its sample and phase files. If `--max-rows` caps a
long run, the summary records `rows_recorded` and `rows_truncated` explicitly;
it never presents a silently partial JSONL file as complete.

### Mechanism A — the interface flip (Wi-Fi → tether)

With BOTH Wi-Fi (LAN) and the hotspot interface up, drop Wi-Fi so the
traffic moves to the tether (iroh migrates the path; the session must
survive it), then bring it back:

```
--flip-cmd    'networksetup -setairportpower en0 off && until ! ifconfig en0 | grep -q "status: active"; do sleep 0.1; done'
--restore-cmd 'networksetup -setairportpower en0 on && until ifconfig en0 | grep -q "status: active"; do sleep 0.1; done'
```

(`en0` is the Wi-Fi interface on the Mac — confirm with
`networksetup -listallhardwareports` first. The `until` loops are the
effect check: `flip` is stamped only once the interface reports inactive,
`restore` only once it is active again.)

### Mechanism B — the forced direct→relay migration (UDP block)

Block UDP to the target so the direct path dies and iroh falls back to
fsn1 — **on BOTH address families**. The M1.4 lesson: a v4-only block lets
iroh escape over v6 and the "relay" run measures nothing. Record the
exact rule set as `direct_block_mechanism` in the JSONL row for the run.
The shape (a `pf` anchor; the addresses are odin-dev's LAN v4 and v6):

```
# /tmp/g3-block.pf
block drop out quick proto udp from any to <odin v4>
block drop out quick inet6 proto udp from any to <odin v6>
```

```
--flip-cmd    'pfctl -a com.apple/g3 -f /tmp/g3-block.pf && pfctl -e; pfctl -a com.apple/g3 -sr | grep -q "proto udp"'
--restore-cmd 'pfctl -a com.apple/g3 -F all; ! pfctl -a com.apple/g3 -sr | grep -q "proto udp"'
```

(`pfctl -sr` is the effect check: the anchor's rules are listed — or, on
restore, no longer listed — before the mark is stamped.)

**The anchor name is load-bearing: `com.apple/g3`, not `g3`.** macOS
evaluates an anchor only where `/etc/pf.conf` *references* it, and the
shipped `pf.conf` references `anchor "com.apple/*"` and nothing else. A
top-level `-a g3` anchor loads fine, LISTS fine under `pfctl -a g3 -sr`, and
blocks NOTHING — the effect check above passes while the packets flow, and
the run silently measures the direct path under a "relay" label.

**D2 — the negative control, once per tethered window, BEFORE any measured
run.** Prove the anchor bites at all, with a rule whose effect is visible
without the fleet:

```sh
printf 'block drop out quick proto udp from any to 1.1.1.1 port 53
' >/tmp/g3-d2.pf
sudo pfctl -a com.apple/g3 -f /tmp/g3-d2.pf && sudo pfctl -e
dig @1.1.1.1 +time=1 +tries=1 example.com    # MUST time out
sudo pfctl -a com.apple/g3 -F all
dig @1.1.1.1 +time=1 +tries=1 example.com    # MUST answer again
```

A `dig` that answers under the block means the anchor is inert: fix that
before collecting anything. Record the control's outcome in the run's
`-context.json` alongside `direct_block_mechanism`.

For this mechanism, keep the UDP block installed until the measured SSH
session has closed: use `--restore-at 190` with the 180-second run above.
The probe's guaranteed restoration runs the command during teardown after
the child exits. This ordering matters because the dialer's audit row records
the path only when the stream opens; it cannot prove a later migration.
The same teardown path catches `SIGINT`, `SIGTERM`, and `SIGHUP`, records the
interrupt, restores, and exits nonzero. The restore settles on its own
allowance (`--restore-grace-ms`, default 30 s — a Wi-Fi radio takes seconds
to come back; the flip's `--grace-ms` never bounds it). **The summary line is
not the signal that the host was restored**: after ANY run, interrupted or
not, read the summary's `actions[]` for a `restore` entry with `code: 0` — a
restore that outran its allowance is recorded with `signal: "SIGTERM"` and
the summary is still printed. If that entry is missing or nonzero, or no
summary was written at all (`SIGKILL`, host power loss, the runtime
crashing), run the restore command by hand and verify its effect before
another attempt.

Verify the block actually bit by reading the **target's served**
`ssh.stream_closed` row after the session. Its open+close observation must be
`path_kind: mixed` (a direct open that closed on relay) or `relay`, never
`direct`. A dialed row that says `direct` is expected for a stream that opened
direct and migrated later; do not use it as the migration proof.

## What to record (per run)

- The three files above (summary JSON, samples JSONL, phases JSONL).
- The paired `ssh.stream_closed` rows read after the session over
  `QueryAudit`: the dialer's `direction: dialed` row and the target's
  `direction: served` row, including `path_kind`, `bytes_up/down`,
  `duration_ms`, `clean`, and `dial_kind`. For mechanism B, the served row is
  the path-migration proof described above.
- In the M2.4 JSONL row: `mechanism` (A | B), `direct_block_mechanism`
  (B: the rule text), `tunnel_down_verified: true`, the iPhone carrier
  (name only), and the summary's `max_inter_echo_gap_ms`,
  `first_echo_after_flip_ms`, `survived`.

Anything that did not survive is a FINDING, recorded as such — the gate
is evaluated at the 2.4 close, and a red number is still the number.
