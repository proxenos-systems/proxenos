#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic check of the LaunchAgent plist selfhost writes on macOS. launchd's
# default grace between SIGTERM and SIGKILL is 5 s (measured 2026-10-06), and
# proxd's shutdown drain writes every in-flight approval's row, so the plist
# sets ExitTimeOut 50 (M6.5-real-fleet.md). launchd.plist(5) types the key as an
# integer, so the row parses the plist with a strict plist reader rather than
# grepping it, and checks the rest of the service definition survived the edit.
#
# selfhost is SOURCED (it stops before its dispatch when not executed) with
# OS=Darwin and PLIST under a scratch dir; write_plist runs for real. Python's
# plistlib is the reader, so the row runs on any host. Registered in
# panoptest.toml.
#
# And of the systemd unit it writes on Linux, the same way, with a `systemctl` that
# does nothing: StartLimitIntervalSec=0 stands in [Unit], where systemd reads it, so
# no default limit ends the restarts (owed release-readiness t9/178). Python's
# configparser is the reader.
# shellcheck disable=SC2016 # the snippet is eval'd inside the sourced shell
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SELFHOST="${SELFHOST_UNDER_TEST:-$here/selfhost}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/selfhost-plist-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

OUT="$(SELFHOST_HOME="$tmp/home" SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' \
  SELFHOST_ARTIFACT_TAG='' FIX="$tmp" "$BASH" -c '
    source "$1"
    OS=Darwin; PLIST="$FIX/agent.plist"
    write_plist
    echo "$PLIST"' _ "$SELFHOST" 2>&1)"
STATUS=$?
if [ "$STATUS" -ne 0 ]; then
  echo "FAIL write_plist: exit $STATUS: $OUT"
  exit 1
fi

if python3 - "$OUT" <<'PY'
import plistlib, sys
with open(sys.argv[1], "rb") as f:
    d = plistlib.load(f)
want = {
    "Label": "systems.proxenos.dogfood",
    "RunAtLoad": True,
    "KeepAlive": True,
    "ProcessType": "Background",
}
bad = [f"{k}={d.get(k)!r}" for k, v in want.items() if d.get(k) != v]
t = d.get("ExitTimeOut")
if type(t) is not int or t != 50:
    bad.append(f"ExitTimeOut={t!r} (want the integer 50)")
if d.get("ProgramArguments", [None])[1:] != ["--state-dir", d["ProgramArguments"][-1]]:
    bad.append(f"ProgramArguments={d.get('ProgramArguments')!r}")
if bad:
    print("FAIL plist: " + "; ".join(bad))
    sys.exit(1)
PY
then
  echo 'PASS plist'
else
  exit 1
fi

OUT="$(SELFHOST_HOME="$tmp/home" SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' \
  SELFHOST_ARTIFACT_TAG='' FIX="$tmp" "$BASH" -c '
    source "$1"
    systemctl() { :; }
    OS=Linux; UNIT_DIR="$FIX/units"; UNIT_PATH="$UNIT_DIR/agent.service"
    write_unit
    echo "$UNIT_PATH"' _ "$SELFHOST" 2>&1)"
STATUS=$?
if [ "$STATUS" -ne 0 ]; then
  echo "FAIL write_unit: exit $STATUS: $OUT"
  exit 1
fi

if python3 - "$OUT" <<'PY'
import configparser, sys
unit = configparser.ConfigParser(interpolation=None)
unit.optionxform = str
with open(sys.argv[1]) as f:
    unit.read_file(f)
want = [("Unit", "StartLimitIntervalSec", "0"), ("Service", "Restart", "on-failure"),
        ("Service", "RestartSec", "2"), ("Service", "LimitNOFILE", "262144"),
        ("Install", "WantedBy", "default.target")]
bad = [f"[{s}] {k}={unit.get(s, k, fallback=None)!r}" for s, k, v in want if unit.get(s, k, fallback=None) != v]
if bad:
    print("FAIL unit: " + "; ".join(bad))
    sys.exit(1)
PY
then
  echo 'PASS unit'
  echo 'test-selfhost-plist: PASSED'
else
  exit 1
fi
