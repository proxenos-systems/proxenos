#!/bin/bash
# gortyn/7.5 L2 arm runner (mac-dev, local). Usage: arm.sh <arm-name>
# Bookmarks mac-dev's chain, launches ONE sandbox from touch-l2-mac whose one step makes one userauth
# sign to github.com with key B, then reads every row after the bookmark. Records only.
set -eu
ARM=${1:?arm name}
HERE=$(cd "$(dirname "$0")" && pwd)
n=1; while [ -e "$HERE/$ARM-$n" ]; do n=$((n+1)); done
D="$HERE/$ARM-$n"; mkdir "$D"
RECIPE=8126d72d-6fb5-49a6-bfd0-2018253f3c53
PUB=$(cat "$HERE/k.pub")
BOOK=$(python3 -I "$HERE/chain.py" last | sed -n 's/^last_sequence=\([0-9]*\).*/\1/p')
echo "$BOOK" > "$D/bookmark"; date -u +%FT%TZ > "$D/start"
ykman list --serials > "$D/serials-before" 2>&1 || true
echo "arm $ARM-$n bookmark $BOOK start $(cat "$D/start") tokens [$(tr '\n' ' ' < "$D/serials-before")] — launching"
STEP="date -u +%FT%T.%NZ; ssh -o BatchMode=yes -o IdentitiesOnly=yes -i /workspace/k.pub -T git@github.com; echo rc=\$?; date -u +%FT%T.%NZ"
~/.proxenos/selfhost/bin/test-client --state-dir ~/.proxenos/selfhost/state recipe launch "$RECIPE" --workspace /private/tmp/claude-501/-Users-dustin-workspace-proxenos/90ba0f71-566c-4f46-aa8f-d9ea6369b159/scratchpad/l2/ws --exec-wall-ms 120000 --exec "$STEP" > "$D/launch.json" 2> "$D/launch.err" || echo "launch exit $?" >> "$D/launch.err"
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
cat "$D/step.txt"; grep -E 'grant\.|counted' "$D/chain.txt"; grep -iE "token_absent|skipp|WARN.*approval" ~/.proxenos/selfhost/logs/proxd.out.log | sed 's/\x1b\[[0-9;]*m//g' | awk -v s="$(cat "$D/start")" '$1 >= s' | tail -3 | cut -c1-300 | tee "$D/warns.txt"; echo "saved $D"
