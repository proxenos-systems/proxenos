#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# t1/07 item 4: runbook §3.6's C-and-paths block, extracted verbatim from the
# runbook given as $1, run under the shell given as $2 (bash|zsh) with a
# stand-in ssh (runs the remote command locally) and a scratch HOME.
# Prints one line per case: stdout's REFUSED, and what is left in reroot-evidence.
set -uo pipefail
RB=$1; SH=$2
BLOCK=$(python3 -I - "$RB" <<'PY'
import sys,re
t=open(sys.argv[1]).read()
blocks=re.findall(r'```sh\n(.*?)```', t, re.S)
hit=[b for b in blocks if "printf 'C=%s\\n'" in b and 'fsn1-agora-paths.txt' in b and 'install' not in b]
assert len(hit)==1, len(hit)
print(re.sub(r'(?m)^ {3}', '', hit[0]).replace('<fsn1>', 'fsn1'), end='')  # the operator fills the placeholder
PY
) || { echo "INSTRUMENT: §3.6 block not found once"; exit 3; }
T=$(mktemp -d "${TMPDIR:-/tmp}/t107-s36.XXXXXX"); T=$(cd "$T" && pwd -P)
mkdir -p "$T/bin" "$T/etc"
cat > "$T/bin/ssh" <<'SSH'
#!/bin/sh
[ -z "${SSHFAIL:-}" ] || { echo "ssh: connect to host fsn1: stand-in failure" >&2; exit 255; }
shift; exec sh -c "$1"
SSH
chmod +x "$T/bin/ssh"
two='root_pub = "/var/lib/agora/root-pub.sec1"\nboot_snapshot = "/var/lib/agora/snapshot.bin"\n'
printf "$two" > "$T/etc/two.toml"
: > "$T/etc/zero.toml"; printf 'other = 1\n' >> "$T/etc/zero.toml"
printf 'root_pub = "/var/lib/agora/root-pub.sec1"\n' > "$T/etc/one.toml"
printf "$two"'root_pub = "/var/lib/agora/second.sec1"\n' > "$T/etc/three.toml"
run() { # case name, unit's --config value, [SSHFAIL=1|RO=1]
  local H="$T/home-$1"; mkdir -p "$H/reroot-evidence"
  printf '[Service]\nExecStart=/usr/bin/proxenos-agora --config %s\n' "$2" > "$H/reroot-evidence/fsn1-agora-unit.txt"
  printf 'root_pub = "/STALE/root"\nboot_snapshot = "/STALE/snap"\n' > "$H/reroot-evidence/fsn1-agora-paths.txt"
  local sshfail= ; [ "${3:-}" = SSHFAIL=1 ] && sshfail=1
  [ "${3:-}" = RO=1 ] && chmod a-w "$H/reroot-evidence"
  local out st; out=$(cd "$H" && HOME="$H" SSHFAIL=$sshfail PATH="$T/bin:$PATH" "$SH" -c "$BLOCK" 2>&1); st=$?
  [ "${3:-}" = RO=1 ] && chmod u+w "$H/reroot-evidence"
  local refused=no; printf '%s\n' "$out" | grep -q '^REFUSED: stop and ask$' && refused=yes
  local f="$H/reroot-evidence/fsn1-agora-paths.txt" rec=absent
  [ -e "$f" ] && rec="$(wc -l < "$f" | tr -d ' ')L$(grep -q STALE "$f" && echo ',STALE')"
  local new=absent; [ -e "$f.new" ] && new="$(wc -l < "$f.new" | tr -d ' ')L"
  local stale; stale=$(ls "$H/reroot-evidence" | grep -c '^fsn1-agora-paths.txt.stale-')
  printf '%-4s %-8s exit=%-3s REFUSED=%-3s record=%-9s .new=%-6s stale-renamed=%s\n' "$SH" "$1" "$st" "$refused" "$rec" "$new" "$stale"
}
run good    "$T/etc/two.toml"
run badC    "relative/agora.toml"
run noC     ""
run sshfail "$T/etc/two.toml" SSHFAIL=1
run zero    "$T/etc/zero.toml"
run one     "$T/etc/one.toml"
run three   "$T/etc/three.toml"
run mvfail  "$T/etc/two.toml" RO=1
