#!/bin/bash
# gortyn/7.5 L1 arm runner (odin-dev). Usage: arm.sh <arm-name>
# Bookmarks odin's chain, launches ONE sandbox from touch-l1-odin whose one step makes one userauth
# sign to github.com with the scratch key, then reads every row after the bookmark. Records only.
set -eu
ARM=${1:?arm name}
HERE=$(cd "$(dirname "$0")" && pwd)
n=1; while [ -e "$HERE/$ARM-$n" ]; do n=$((n+1)); done
D="$HERE/$ARM-$n"; mkdir "$D"
RECIPE=58827aec-c759-4cc7-8933-ada70b0cd377
PUB=$(cat "$HERE/k.pub")
BOOK=$(python3 -I "$HERE/chain.py" 79803 | sed -n 's/^last_sequence=\([0-9]*\).*/\1/p')
echo "$BOOK" > "$D/bookmark"
date -u +%FT%TZ > "$D/start"
echo "arm $ARM-$n bookmark $BOOK start $(cat "$D/start") — launching (the prompt opens ~5-25 s from now)"
STEP="printf '%s\n' '$PUB' > /tmp/k.pub; date -u +%FT%T.%NZ; ssh -o BatchMode=yes -o IdentitiesOnly=yes -i /tmp/k.pub -T git@github.com; echo rc=\\\$?; date -u +%FT%T.%NZ"
ssh -o BatchMode=yes odin-dev "~/.proxenos/selfhost/bin/test-client --state-dir ~/.proxenos/selfhost/state recipe launch $RECIPE --exec-wall-ms 120000 --exec \"$STEP\"" > "$D/launch.json" 2> "$D/launch.err" || echo "launch exit $?" >> "$D/launch.err"
date -u +%FT%TZ > "$D/end"
python3 -I - "$D/launch.json" > "$D/step.txt" <<'PY'
import json, base64, sys
t = open(sys.argv[1]).read()
d = json.loads(t[t.index("{"):])
print("sandbox", d["launch"]["sandbox_id"], "kind", d["launch"]["kind"], "destroyed", d.get("destroyed"))
for s in d["steps"]:
    print("exit", s["exit_code"], "wall_ms", s["wall_time_elapsed_ms"])
    print("stdout:", base64.b64decode(s["stdout_base64"]).decode(errors="replace"))
    print("stderr:", base64.b64decode(s["stderr_base64"]).decode(errors="replace"))
PY
python3 -I "$HERE/chain.py" "$BOOK" > "$D/chain.txt"
cat "$D/step.txt"; grep -v '^last_sequence' "$D/chain.txt" | grep -E 'grant\.|counted' ; echo "saved $D"
