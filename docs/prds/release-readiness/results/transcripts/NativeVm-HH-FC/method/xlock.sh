# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# X1 guest half: hold flock (then OFD) while the host probes; then probe while the host holds.
for kind in flock fcntl; do
  opt=""; [ $kind = fcntl ] && opt=--fcntl
  : > "$HOME/.hhxlock"
  flock $opt -x "$HOME/.hhxlock" sh -c ": > /workspace/LOCKED.$kind; sleep 12"
  while [ ! -e /workspace/HOSTLOCKED.$kind ]; do sleep 0.5; done; sleep 1
  if flock $opt -n -x "$HOME/.hhxlock" true; then r=FAIL_no_exclusion; else r=PASS_excluded; fi
  hh w=x1_guest_probe_while_host_holds kind=$kind result=$r
  while [ ! -e /workspace/HOSTDONE.$kind ]; do sleep 0.5; done
done
