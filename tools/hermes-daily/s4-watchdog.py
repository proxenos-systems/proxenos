# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Guest-side runaway guard for S4's long stages. S4 run B wedged the guest:
# a mutant fork-bombed past cargo-mutants' process-group kill, and PID 1 never
# reaps (future/0192), so nothing inside could fork again. This loop is started
# BEFORE the work and never forks: it reads /proc and, on a runaway (too many
# processes, or a sustained load spike), sends SIGKILL to every process but
# PID 1 and itself. The stage's exec then ends, the launch's later steps fail
# fast, and the launch CLI destroys the sandbox as it does after any last step.
#
#   python s4-watchdog.py <log> [max_procs] [max_load] [strikes]
import os
import sys
import time

log, max_procs, max_load, strikes = sys.argv[1], int(sys.argv[2] if len(sys.argv) > 2 else 5000), \
    float(sys.argv[3] if len(sys.argv) > 3 else 120), int(sys.argv[4] if len(sys.argv) > 4 else 3)


def note(msg):
    with open(log, "a") as f:
        f.write("%d %s\n" % (time.time(), msg))


note("watchdog start pid=%d max_procs=%d max_load=%.0f strikes=%d" % (os.getpid(), max_procs, max_load, strikes))
hits = 0
while True:
    procs = sum(1 for d in os.listdir("/proc") if d.isdigit())
    with open("/proc/loadavg") as f:
        load = float(f.read().split()[0])
    if procs > max_procs:
        hits = strikes
    elif load > max_load:
        hits += 1
    else:
        hits = 0
    if hits >= strikes:
        note("RUNAWAY procs=%d load=%.1f: kill(-1, SIGKILL)" % (procs, load))
        os.kill(-1, 9)
        time.sleep(5)
        procs = sum(1 for d in os.listdir("/proc") if d.isdigit())
        note("after kill: procs=%d; watchdog exits" % procs)
        sys.exit(0)
    time.sleep(2)
