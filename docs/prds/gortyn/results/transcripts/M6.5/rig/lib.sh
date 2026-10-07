# gortyn/6.5 host rig library (bash; sourced). §4.1: per launch a fresh <ws>/<hs> under
# $FLAG/<label>-<n>/, a bookmark (newest sequence) before it, a whole-second host T0, the advisory
# sampler started before and killed when the launch returns, a PROVISIONAL capture after it.
. "$(dirname "${BASH_SOURCE[0]}")/rig.env"

hires() { perl -MTime::HiRes=time -e 'printf "%.6f\n", time'; }
hmono() { perl -MTime::HiRes=clock_gettime,CLOCK_MONOTONIC -e 'printf "%.6f\n", clock_gettime(CLOCK_MONOTONIC)'; }
stamp() { printf 'wall=%s mono=%s' "$(hires)" "$(hmono)"; }
utc() { date -u +%FT%TZ; }

# prep_launch <label> <guest-script> -> sets D (fresh dir, never reused)
prep_launch() {
  local label=$1 script=$2 n=1
  while [ -e "$FLAG/$label-$n" ]; do n=$((n + 1)); done
  D="$FLAG/$label-$n"
  mkdir "$D"; mkdir "$D/ws" "$D/hs" "$D/host" "$D/ws/keys" "$D/ws/out" "$D/ws/hs" "$D/hs/ssh"
  cp "$script" "$D/ws/arm.sh"
  cp "$RIG/guest/lib.sh" "$D/ws/lib.sh"
  cp "$RIG/guest/ssh-log.sh" "$D/ws/ssh-log.sh"
  cp "$KEYS/K_F.pub" "$KEYS/K_U.pub" "$KEYS/K_X.pub" "$KEYS/fetch.pub" "$D/ws/keys/"
  cp "$RIG/guest/ssh-config" "$D/hs/ssh/config"
  shasum -a 256 "$D/ws/arm.sh" "$D/ws/lib.sh" "$D/ws/ssh-log.sh" "$D/hs/ssh/config" "$D/ws/keys/"*.pub > "$D/host/inputs.sha256"
}

# start_launch <recipe-id> <wall-ms> <phase>... (in $D; background) -> LPID
start_launch() {
  local rid=$1 wall=$2; shift 2
  local args=() p
  for p in "$@"; do args+=(--exec "sh /workspace/arm.sh $p"); done
  BOOKMARK=$(bun "$RIG/harvest.mjs" newest)
  T0=$(date -u +%s)
  { echo "T0=$T0"; printf '%s\n' "${ARM_ENV:-}"; } > "$D/ws/arm.env"
  {
    echo "recipe=$rid wall_ms=$wall phases=$*"
    echo "bookmark=$BOOKMARK"
    echo "T0=$T0"
  } > "$D/host/meta.txt"
  perl "$RIG/sampler.pl" "$D/host/sampler.log" 1800 & SPID=$!
  echo "launch_start $(stamp) utc=$(utc)" >> "$D/host/meta.txt"
  "$TC" --state-dir "$SD" recipe launch "$rid" --workspace "$D/ws" --harness "$D/hs" \
    --exec-wall-ms "$wall" "${args[@]}" > "$D/host/launch.json" 2> "$D/host/launch.err" &
  LPID=$!
  echo "launch_pid=$LPID sampler_pid=$SPID" >> "$D/host/meta.txt"
}

# finish_launch: waits for the launch, ends the sampler (its named end), renders the record,
# takes the PROVISIONAL capture from the bookmark.
finish_launch() {
  local rc=0
  wait "$LPID" || rc=$?
  echo "launch_end $(stamp) utc=$(utc) exit=$rc" >> "$D/host/meta.txt"
  kill -TERM "$SPID" 2>/dev/null || true
  wait "$SPID" 2>/dev/null || true
  {
    jq -r '"sandbox \(.launch.sandbox_id) kind \(.launch.kind) destroyed \(.destroyed)"' "$D/host/launch.json" 2>/dev/null || cat "$D/host/launch.err"
    jq -r '.steps[]? | "\n### step exit=\(.exit_code) wall=\(.wall_time_elapsed_ms)ms\n" + ((.stdout_base64 // "") | @base64d) + ((.stderr_base64 // "") | @base64d)' "$D/host/launch.json" 2>/dev/null
  } > "$D/host/launch.txt"
  SANDBOX=$(jq -r '.launch.sandbox_id // empty' "$D/host/launch.json" 2>/dev/null || true)
  echo "sandbox=$SANDBOX" >> "$D/host/meta.txt"
  bun "$RIG/harvest.mjs" capture "$BOOKMARK" "$D/host/provisional" > "$D/host/provisional.summary" || true
  LRC=$rc
}
