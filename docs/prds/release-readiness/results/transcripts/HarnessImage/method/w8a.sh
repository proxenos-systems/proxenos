# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W8a: start a detached pi install, end the step mid-install (the launch's destroy follows).
setsid npm install -g --ignore-scripts "@earendil-works/pi-coding-agent@$PI" </dev/null >"$HOME/w8a.log" 2>&1 &
sleep __K__
if for p in /proc/[0-9]*; do tr "\0" " " < $p/cmdline 2>/dev/null; echo; done | grep -q "[i]nstall -g" && [ ! -e "$npm_config_prefix/bin/pi" ]; then hh w=w8a_interrupt state=mid_install
else hh w=w8a_interrupt state=instrument_error; fi
