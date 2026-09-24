#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 P4-58 — the joint demo (the gortyn capstone, shared with phases
# 2 and 3). From R (mac-dev), a live `ssh <T>.mesh` session to T (frigg)
# whose userauth signature is brokered across the mesh to K (odin-dev)'s
# upstream agent through `proxenos/agent/1`, judged by K against
# `requester = R`; the network flip (Wi-Fi → tether, mechanism A) is on R and
# BOTH connections (the bridge to T and the tenant connection to K) survive.
#
#   demo.sh preflight --demo-key PUB --test-client PATH --state-dir DIR
#                     --log FILE --k-ssh TARGET --k-test-client PATH
#                     --k-state-dir DIR --k-agent-sock PATH --t-ssh TARGET
#                     --t-test-client PATH --t-state-dir DIR --demo-since SEQ
#                     --tether-if IF [--wifi-if en0] [--uses-cap 44]
#                     [--ssh-config FILE] [--interval 100] [--duration 180]
#                     [--flip-at 60] [--restore-at 120]
#                     [--r-hint SEQ] [--k-hint SEQ] [--t-hint SEQ] [--out-dir DIR]
#       Every check PASS|FAIL. Only when ALL pass does it take the bookmarks
#       (each seat's chain tail, AFTER the warm-up sign so the warm-up stays
#       outside the demo window) and write M4.6-demo-context.json — the one
#       input `record` and `extract` read (every flag above, the door, the
#       uses spent, the three clocks, the bookmarks).
#   demo.sh record [--out-dir DIR]
#       Refuses without a fresh (<= 15 min) all-PASS context. `asciinema rec`
#       of the session (`_session`), then the typescript rendered from the cast
#       by `demo-extract.mjs render-typescript` (no dependency on `asciinema
#       cat`, whose meaning changed in 3.x). The session takes THREE signs: the
#       rtt-probe's own `ssh … cat` session (sign 1, alive across the flip),
#       the on-tether `sign2` at flip + 30 s, and `sign3` after the probe ends
#       (≥ 60 s after the restore); each stamped into M4.6-demo-marks.jsonl.
#   demo.sh extract --head SHA --proxd-current SHORT [--out-dir DIR]
#       BEFORE any restart: each seat's tail read as the until-bookmark, the
#       three seats harvested over [since, until] (harvest-m34.mjs — paged,
#       all kinds) into M4.6-demo-audit-<seat>.jsonl, R's log windowed to the
#       session into M4.6-demo-mesh-log-mac-dev.txt, then `demo-extract.mjs
#       judge` (the three survival reads) writes M4.6-demo-rows.jsonl and the
#       demo sidecar M4.6-demo-run.json. Exit 0 clean, 1 findings, 2 a problem.
#   demo.sh --self-test       hermetic: shimmed ssh/ssh-add/ifconfig/scutil/
#                             test-client; the banner, the context gate, a
#                             clean preflight writing the context and a FAIL
#                             writing none.
#
# A take spends 4 of the demo record's 50 uses (the warm-up + three signs);
# preflight refuses above --uses-cap (44 — a take started at 44 ends at 48,
# leaving G6 omission's held sign its use with one to spare), READ from K's
# chain (the `grant.allowed{…-demo, counted}` rows since --demo-since), never
# typed in.
#
# The preflight's reads of K and T ride R's mesh (both are loopback-only),
# so each leaves an `ssh.stream_closed` on R and on the seat read. They are
# kept out of the demo's evidence by construction: the remote reads come
# first and R's bookmark LAST; T's tail is read twice (the second read, from
# the first's tail, is one page), so exactly ONE R→T session closes after
# T's bookmark, and the context records it for the judge to drop by order.
# Neither alias may resolve its IdentityAgent to the door (a read would then
# sign through K and spend a forwarding record).
# The door path is read from `ssh -G <T>.mesh` (never assumed); the literal
# `<uuid>.mesh` name is used (the alias limit, P4-52). No key material ever
# enters the recording — only the PUBLIC fingerprints and exit codes.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
rtt_probe="${M46_RTT_PROBE:-$repo_root/tools/gortyn-m23/rtt-probe.mjs}"
harvest="${M46_HARVEST_OVERRIDE:-$repo_root/tools/gortyn-m34/harvest-m34.mjs}"
demo_extract="$here/demo-extract.mjs"
run_m46="$here/run-m46.sh"
default_out="$repo_root/docs/prds/gortyn/results/transcripts"
transcripts="${M46_TRANSCRIPTS:-$repo_root/docs/prds/gortyn/results/transcripts}"

die() { printf 'demo: %s\n' "$*" >&2; exit 2; }
iso_now() { node -e 'process.stdout.write(new Date().toISOString())'; }

# The seat facts, loaded from the committed fleet-ops record (never flags).
eval "$(node --input-type=module -e "
import { loadFleetFacts, SEAT_UUIDS, ENDPOINT_HEX, FORWARDING_RECORDS } from '$here/m46-common.mjs';
const f = loadFleetFacts('$transcripts');
const kv = { R_UUID: SEAT_UUIDS['mac-dev'], K_UUID: SEAT_UUIDS['odin-dev'], T_UUID: SEAT_UUIDS.frigg,
  K_HEX: ENDPOINT_HEX['odin-dev'], T_HEX: ENDPOINT_HEX.frigg, DEMO_FP: f.keys.demo.fingerprint,
  DOOR_FPS: [f.keys.counted.fingerprint, f.keys.control.fingerprint, f.keys.demo.fingerprint].sort().join(' '),
  DEMO_GRANT: FORWARDING_RECORDS.demo.grant_id };
for (const [k, v] of Object.entries(kv)) console.log(k + '=' + JSON.stringify(v));
")"

OUT="$default_out"

# --- context -----------------------------------------------------------------
ctx_file() { printf '%s/M4.6-demo-context.json' "$OUT"; }
# `ctx KEY.PATH` prints one context value (empty when absent).
ctx() { node -e 'const c=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")); const v=process.argv[2].split(".").reduce((o,k)=>o==null?o:o[k],c); process.stdout.write(v==null?"":String(v))' "$(ctx_file)" "$1"; }

require_fresh_context() {
  [[ -f "$(ctx_file)" ]] || die "no $(ctx_file) — run preflight first"
  node -e '
const c = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
if (c.all_pass !== true) { console.error("demo: the context is not all-PASS"); process.exit(2); }
const age = (Date.now() - Date.parse(c.preflight_at)) / 60000;
if (!(age >= 0 && age <= Number(process.argv[2]))) { console.error(`demo: the preflight is ${age.toFixed(1)} min old — re-run it (a take must follow a fresh preflight)`); process.exit(2); }
' "$(ctx_file)" "${M46_CONTEXT_MAX_MIN:-15}"
}

# The ssh option set, with each option's REASON — printed in the banner and
# used on every demo ssh. IdentityAgent is the door from `ssh -G`.
ssh_opts() { # $1 door, $2 demo key, $3 ssh config or ""
  printf -- '%s-o IdentityAgent=%s -o IdentitiesOnly=yes -i %s -o ControlMaster=no -o ControlPath=none -o BatchMode=yes' \
    "${3:+-F $3 }" "$1" "$2"
}

banner() { # $1 door
  cat <<EOF
== gortyn/4.6 joint demo — $(iso_now) ==
R (roams)      = $R_UUID    the host door forwards to K
K (holds keys) = $K_UUID    serves proxenos/agent/1, signs with the demo key
T (.mesh)      = $T_UUID    the bridge target, reached as core@$T_UUID.mesh
demo key       = $DEMO_FP  (public fingerprint; no private half ever recorded)
door           = $1  (read from ssh -G $T_UUID.mesh)
ssh options and why:
  IdentityAgent=<door>   route signing to the host door → K, not R's own agent
  IdentitiesOnly=yes     offer ONLY the demo key (no agent walk)
  -i <demo.pub>          the public half; the private stays on K
  ControlMaster=no       one stream per sign (the join needs it)
  ControlPath=none       no shared master to add stray rows
  BatchMode=yes          never prompt (non-interactive)
  target = the LITERAL $T_UUID.mesh   (the alias limit, P4-52)
EOF
}

discover_door() { # $1 ssh config or ""
  ssh ${1:+-F "$1"} -G "$T_UUID.mesh" 2>/dev/null | awk 'tolower($1)=="identityagent"{print $2; exit}'
}

mark() { # $1 name, [$2 exit] — one line in M4.6-demo-marks.jsonl, the probe's {mark, iso, unix} shape
  node -e '
const [file, mark, exit] = process.argv.slice(1);
const d = new Date();
const rec = { mark, iso: d.toISOString(), unix: d.getTime() / 1000 };
if (exit !== "") rec.exit = Number(exit);
require("fs").appendFileSync(file, JSON.stringify(rec) + "\n");
' "$OUT/M4.6-demo-marks.jsonl" "$1" "${2:-}"
}

# --- preflight ---------------------------------------------------------------
cmd_preflight() {
  local demo_key="" tc="" sd="" log="" k_ssh="" k_tc="" k_sd="" k_sock="" t_ssh="" t_tc="" t_sd="" demo_since=""
  local tether_if="" wifi_if="en0" uses_cap=44 ssh_config="" interval=100 duration=180 flip_at=60 restore_at=120
  local r_hint=0 k_hint=0 t_hint=0
  while (($#)); do
    case "$1" in
      --demo-key) demo_key="${2:?}"; shift 2 ;;
      --test-client) tc="${2:?}"; shift 2 ;;
      --state-dir) sd="${2:?}"; shift 2 ;;
      --log) log="${2:?}"; shift 2 ;;
      --k-ssh) k_ssh="${2:?}"; shift 2 ;;
      --k-test-client) k_tc="${2:?}"; shift 2 ;;
      --k-state-dir) k_sd="${2:?}"; shift 2 ;;
      --k-agent-sock) k_sock="${2:?}"; shift 2 ;;
      --t-ssh) t_ssh="${2:?}"; shift 2 ;;
      --t-test-client) t_tc="${2:?}"; shift 2 ;;
      --t-state-dir) t_sd="${2:?}"; shift 2 ;;
      --demo-since) demo_since="${2:?}"; shift 2 ;;
      --tether-if) tether_if="${2:?}"; shift 2 ;;
      --wifi-if) wifi_if="${2:?}"; shift 2 ;;
      --uses-cap) uses_cap="${2:?}"; shift 2 ;;
      --ssh-config) ssh_config="${2:?}"; shift 2 ;;
      --interval) interval="${2:?}"; shift 2 ;;
      --duration) duration="${2:?}"; shift 2 ;;
      --flip-at) flip_at="${2:?}"; shift 2 ;;
      --restore-at) restore_at="${2:?}"; shift 2 ;;
      --r-hint) r_hint="${2:?}"; shift 2 ;;
      --k-hint) k_hint="${2:?}"; shift 2 ;;
      --t-hint) t_hint="${2:?}"; shift 2 ;;
      --out-dir) OUT="${2:?}"; shift 2 ;;
      *) die "preflight: unknown argument $1" ;;
    esac
  done
  local v
  for v in demo_key tc sd log k_ssh k_tc k_sd k_sock t_ssh t_tc t_sd demo_since tether_if; do
    [[ -n "${!v}" ]] || die "preflight: --${v//_/-} is required"
  done
  [[ "$demo_since" =~ ^[0-9]+$ && "$uses_cap" =~ ^[0-9]+$ ]] || die "--demo-since/--uses-cap must be decimals"
  mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd -P)"
  rm -f "$(ctx_file)"

  local fails=0 checks=()
  check() { # $1 label, $2 0 = pass
    if [[ "$2" == 0 ]]; then printf 'PASS  %s\n' "$1"; checks+=("PASS $1"); else printf 'FAIL  %s\n' "$1"; checks+=("FAIL $1"); fails=$((fails + 1)); fi
  }
  local rc

  rc=1; [[ "$(ssh-keygen -lf "$demo_key" 2>/dev/null | awk '{print $2}')" == "$DEMO_FP" ]] && rc=0
  check "the demo key's public half is $DEMO_FP" "$rc"
  local door; door="$(discover_door "$ssh_config" || true)"
  rc=1; [[ -n "$door" && -S "$door" ]] && rc=0
  check "ssh -G names the IdentityAgent door and it is a socket (${door:-none})" "$rc"
  # The take splices these into ONE ssh command line (the rtt-probe's --cmd
  # is a single string), so a path with whitespace would split mid-take.
  rc=0; [[ "$door$demo_key$ssh_config" =~ [[:space:]] ]] && rc=1
  check "the door, demo key and ssh config paths carry no whitespace" "$rc"
  # The tunnel-down rule: no WireGuard peers, no connected macOS VPN service.
  rc=0
  if command -v wg >/dev/null 2>&1 && [[ -n "$(wg show 2>/dev/null)" ]]; then rc=1; fi
  if command -v scutil >/dev/null 2>&1 && scutil --nc list 2>/dev/null | grep -q '(Connected)'; then rc=1; fi
  check "no tunnel up (wg show empty, no connected scutil --nc service)" "$rc"
  rc=1; ifconfig "$wifi_if" 2>/dev/null | grep -q 'status: active' && rc=0
  check "Wi-Fi ($wifi_if) active" "$rc"
  rc=1; ifconfig "$tether_if" 2>/dev/null | grep -q 'status: active' && rc=0
  check "the tether ($tether_if) active — the flip needs somewhere to go" "$rc"
  rc=0; ssh ${ssh_config:+-F "$ssh_config"} -O check "core@$T_UUID.mesh" >/dev/null 2>&1 && rc=1
  check "no ssh ControlMaster to T at the configured ControlPath" "$rc"
  # EXACTLY the three seq-5 forwarding keys (counted, control, demo): any
  # other socket (the `Host *` Bitwarden agent before `enable
  # --identity-agent` ran) lists different keys.
  local listing=""; [[ -n "$door" ]] && listing="$(SSH_AUTH_SOCK="$door" ssh-add -l 2>/dev/null || true)"
  rc=1; [[ "$(printf '%s\n' "$listing" | awk '{print $2}' | grep '^SHA256:' | sort | tr '\n' ' ' | sed 's/ $//')" == "$DOOR_FPS" ]] && rc=0
  check "the door lists exactly the three seq-5 forwarding keys (counted, control, demo)" "$rc"
  # The preflight's own reads of K and T must authenticate with the
  # operator's key, never through the door (a sign there would spend a
  # forwarding record and land on K's chain beside the demo).
  local alias_agent
  for alias_agent in "$k_ssh" "$t_ssh"; do
    rc=0; [[ -n "$door" && "$(ssh -G "$alias_agent" 2>/dev/null | awk 'tolower($1)=="identityagent"{print $2; exit}')" == "$door" ]] && rc=1
    check "ssh to $alias_agent does not sign through the door" "$rc"
  done
  rc=1; ssh -o BatchMode=yes "$k_ssh" "SSH_AUTH_SOCK=$k_sock ssh-add -l" 2>/dev/null | grep -qF "$DEMO_FP" && rc=0
  check "K's upstream agent holds the demo key" "$rc"
  rc=1; M46_LOG="$log" M46_K="$K_HEX" M46_T="$T_HEX" node --input-type=module -e "
import { readFileSync } from 'node:fs';
import { pathReports } from '$here/m46-common.mjs';
const text = readFileSync(process.env.M46_LOG, 'utf8');
const nowUs = Date.now() * 1000;
const fresh = (hex) => pathReports(text, hex).some((p) => p.tsUs != null && nowUs - p.tsUs <= 60e6);
process.exit(fresh(process.env.M46_K) && fresh(process.env.M46_T) ? 0 : 1);
" 2>/dev/null && rc=0
  check "a path_report for K AND T in the last 60 s of R's log (log_level info,mesh=debug)" "$rc"
  local uses_spent=""
  uses_spent="$(ssh -o BatchMode=yes "$k_ssh" "$k_tc --state-dir $k_sd query-audit --kind grant.allowed --limit 10000 --since $demo_since" 2>/dev/null \
    | node -e '
const rows = JSON.parse(require("fs").readFileSync(0, "utf8"));
if (!Array.isArray(rows) || rows.length >= 10000) process.exit(1);
process.stdout.write(String(rows.filter((r) => r.payload?.grant_id === process.argv[1] && r.payload?.counted === true).length));
' "$DEMO_GRANT" 2>/dev/null || true)"
  rc=1; [[ "$uses_spent" =~ ^[0-9]+$ && "$uses_spent" -le "$uses_cap" ]] && rc=0
  check "demo uses spent (${uses_spent:-unread}, from K's chain) <= cap ($uses_cap)" "$rc"
  rc=1; node "$rtt_probe" --self-test >/dev/null 2>&1 && rc=0
  check "rtt-probe --self-test" "$rc"
  if ((fails > 0)); then
    printf -- '-- %d check(s) failed — no context written, no sign spent on a warm-up --\n' "$fails" >&2
    return 1
  fi
  rc=1; ssh $(ssh_opts "$door" "$demo_key" "$ssh_config") "core@$T_UUID.mesh" true >/dev/null 2>&1 && rc=0
  check "warm-up ssh core@T.mesh true (1 use)" "$rc"
  ((fails == 0)) || { printf -- '-- the warm-up failed — no context written --\n' >&2; return 1; }

  # The clocks (recorded, never differenced) and the bookmarks, AFTER the
  # warm-up so its rows stay outside the demo window. The remote reads come
  # first and R's bookmark LAST (see the header); T's tail twice.
  local clock_r clock_k clock_t since_r since_k since_t t_first t_mesh=0
  local tail_of='process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).tail))'
  clock_k="$(ssh -o BatchMode=yes "$k_ssh" 'date -u +%Y-%m-%dT%H:%M:%SZ')"
  clock_t="$(ssh -o BatchMode=yes "$t_ssh" 'date -u +%Y-%m-%dT%H:%M:%SZ')"
  since_k="$(bash "$run_m46" bookmark --seat odin-dev --test-client "$k_tc" --state-dir "$k_sd" --ssh "$k_ssh" --hint "$k_hint" | node -e "$tail_of")"
  t_first="$(bash "$run_m46" bookmark --seat frigg --test-client "$t_tc" --state-dir "$t_sd" --ssh "$t_ssh" --hint "$t_hint" | node -e "$tail_of")"
  since_t="$(bash "$run_m46" bookmark --seat frigg --test-client "$t_tc" --state-dir "$t_sd" --ssh "$t_ssh" --hint "$((t_first > 0 ? t_first - 1 : 0))" | node -e "$tail_of")"
  # Whether T's reads rode R's mesh (a `.mesh` host or proxenos-ssh as the
  # ProxyCommand) — then the second read's session closes after since_t.
  local t_resolved; t_resolved="$(ssh -G "$t_ssh" 2>/dev/null || true)"
  if awk 'tolower($1)=="hostname" && $2 ~ /\.mesh$/ {f=1} tolower($1)=="proxycommand" && /proxenos/ {f=1} END {exit !f}' <<<"$t_resolved"; then t_mesh=1; fi
  clock_r="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  since_r="$(bash "$run_m46" bookmark --seat mac-dev --test-client "$tc" --state-dir "$sd" --hint "$r_hint" | node -e "$tail_of")"

  printf '%s\n' "${checks[@]}" | node -e '
const [file, ...kv] = process.argv.slice(1);
const a = Object.fromEntries(kv.map((s) => { const i = s.indexOf("="); return [s.slice(0, i), s.slice(i + 1)]; }));
const checks = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const ctx = {
  preflight_at: new Date().toISOString(), all_pass: true, checks,
  r_uuid: a.R_UUID, k_uuid: a.K_UUID, t_uuid: a.T_UUID, demo_key: a.demo_key, demo_key_fp: a.DEMO_FP, demo_grant_id: a.DEMO_GRANT,
  door: a.door, ssh_config: a.ssh_config || null, wifi_if: a.wifi_if, tether_if: a.tether_if,
  probe: { interval_ms: Number(a.interval), duration_s: Number(a.duration), flip_at_s: Number(a.flip_at), restore_at_s: Number(a.restore_at) },
  uses_spent_before: Number(a.uses_spent), uses_cap: Number(a.uses_cap),
  clocks: { r: a.clock_r, k: a.clock_k, t: a.clock_t },
  r: { test_client: a.tc, state_dir: a.sd, log: a.log },
  k: { ssh: a.k_ssh, test_client: a.k_tc, state_dir: a.k_sd },
  t: { ssh: a.t_ssh, test_client: a.t_tc, state_dir: a.t_sd },
  bookmarks: { since: { r: Number(a.since_r), k: Number(a.since_k), t: Number(a.since_t) }, t_first: Number(a.t_first), t_sessions_after_since: Number(a.t_mesh) },
};
require("fs").writeFileSync(file, JSON.stringify(ctx, null, 2) + "\n");
' "$(ctx_file)" "R_UUID=$R_UUID" "K_UUID=$K_UUID" "T_UUID=$T_UUID" "DEMO_FP=$DEMO_FP" "DEMO_GRANT=$DEMO_GRANT" \
    "demo_key=$demo_key" "door=$door" "ssh_config=$ssh_config" "wifi_if=$wifi_if" "tether_if=$tether_if" \
    "interval=$interval" "duration=$duration" "flip_at=$flip_at" "restore_at=$restore_at" \
    "uses_spent=$uses_spent" "uses_cap=$uses_cap" "clock_r=$clock_r" "clock_k=$clock_k" "clock_t=$clock_t" \
    "tc=$tc" "sd=$sd" "log=$log" "k_ssh=$k_ssh" "k_tc=$k_tc" "k_sd=$k_sd" "t_ssh=$t_ssh" "t_tc=$t_tc" "t_sd=$t_sd" \
    "since_r=$since_r" "since_k=$since_k" "since_t=$since_t" "t_first=$t_first" "t_mesh=$t_mesh"
  printf -- '-- all checks PASS; context + bookmarks (R %s, K %s, T %s) → %s --\n' "$since_r" "$since_k" "$since_t" "$(ctx_file)" >&2
}

# --- the recorded session ----------------------------------------------------
cmd_session() {
  while (($#)); do case "$1" in --out-dir) OUT="${2:?}"; shift 2 ;; *) die "_session: unknown argument $1" ;; esac; done
  require_fresh_context
  local door demo_key ssh_config tc sd wifi tether log interval duration flip_at restore_at
  door="$(ctx door)"; demo_key="$(ctx demo_key)"; ssh_config="$(ctx ssh_config)"; tc="$(ctx r.test_client)"; sd="$(ctx r.state_dir)"
  wifi="$(ctx wifi_if)"; tether="$(ctx tether_if)"; log="$(ctx r.log)"
  interval="$(ctx probe.interval_ms)"; duration="$(ctx probe.duration_s)"; flip_at="$(ctx probe.flip_at_s)"; restore_at="$(ctx probe.restore_at_s)"
  local opts; opts="$(ssh_opts "$door" "$demo_key" "$ssh_config")"
  banner "$door"
  printf '\n-- the door serves these keys --\n'
  SSH_AUTH_SOCK="$door" ssh-add -l || true
  # What a technical viewer should watch for (take 1's cast showed none of it).
  cat <<CARD

-- what to watch --
R (this Mac) holds NO private key. Every ssh signature it needs is asked of K
over the mesh (proxenos/agent/1); K runs its OWN grant verdict (requester = R,
the counted demo record) and its agent signs. T sees an ordinary pubkey login.
R holds two independent mesh connections: the ssh BRIDGE to T (the session's
bytes) and the agent TENANT to K (the signing requests).
  +${flip_at}s   Wi-Fi ($wifi) goes OFF. Both connections must MIGRATE to the tether ($tether)
         without a reconnect: no conn_closed / conn_registered line may appear below.
  +$((flip_at + 30))s   a FRESH login to T while on the tether: a new signature crosses the
         tenant connection on whatever path it now rides.
  +${restore_at}s  Wi-Fi comes back; the paths should return to direct.
The live lines: '+NNNs' is a status tick (interfaces; each peer's path + smoothed
RTT from R's path_report); '>>>' is an event (a probe phase, a path change, an
agent stream to K, a bridge session to T closing).
CARD
  mark session_start
  local session_iso; session_iso="$(iso_now)"

  printf '\n-- sign 1: the rtt-probe drives a live session across the flip (mechanism A) --\n'
  node "$rtt_probe" \
    --cmd "ssh $opts core@$T_UUID.mesh cat" \
    --interval "$interval" --duration "$duration" \
    --out "$OUT/M4.6-demo-samples.jsonl" --phases "$OUT/M4.6-demo-phases.jsonl" \
    --flip-cmd "networksetup -setairportpower $wifi off && until ! ifconfig $wifi | grep -q 'status: active'; do sleep 0.1; done" --flip-at "$flip_at" \
    --restore-cmd "networksetup -setairportpower $wifi on && until ifconfig $wifi | grep -q 'status: active'; do sleep 0.1; done" --restore-at "$restore_at" \
    --relay managed > "$OUT/M4.6-demo-probe.json" &
  local probe_pid=$!
  node "$demo_extract" ticker --log "$log" --phases "$OUT/M4.6-demo-phases.jsonl" --k-hex "$K_HEX" --t-hex "$T_HEX" \
    --wifi-if "$wifi" --tether-if "$tether" --until-pid "$probe_pid" &
  local ticker_pid=$!

  sleep "$((flip_at + 30))"
  printf '\n-- sign 2: a fresh ssh login to T while Wi-Fi is off (the signature is asked of K) --\n'
  local rc=0
  ssh $opts "core@$T_UUID.mesh" true || rc=$?
  mark sign2 "$rc"; echo "sign2: ssh core@T.mesh true -> exit $rc"

  wait "$probe_pid" || true
  wait "$ticker_pid" || true
  printf '\n-- sign 3: a fresh login after Wi-Fi is back --\n'
  rc=0; ssh $opts "core@$T_UUID.mesh" true || rc=$?
  mark sign3 "$rc"; echo "sign3: ssh core@T.mesh true -> exit $rc"

  node "$demo_extract" story --probe "$OUT/M4.6-demo-probe.json" --phases "$OUT/M4.6-demo-phases.jsonl" --log "$log" \
    --k-hex "$K_HEX" --t-hex "$T_HEX" --since-iso "$session_iso" || echo "(the closing card could not be rendered)"

  printf '\n-- tag 98 now (after the restore): both peers --\n'
  "$tc" --state-dir "$sd" fleet status 2>/dev/null | node -e '
const s = JSON.parse(require("fs").readFileSync(0, "utf8"));
for (const [name, uuid] of [["K", process.argv[1]], ["T", process.argv[2]]]) {
  const p = (s.peers ?? []).find((x) => x.device_uuid === uuid);
  console.log(`${name} ${uuid}: ${p ? `${p.presence} ${p.path_kind ?? "-"} rtt ${p.rtt_ms ?? "-"} ms` : "not a peer"}`);
}' "$K_UUID" "$T_UUID" || echo "(tag 98 unreadable)"
  mark session_end
  printf '\n== demo session complete — %s ==\n' "$(iso_now)"
}

# --- record ------------------------------------------------------------------
cmd_record() {
  while (($#)); do case "$1" in --out-dir) OUT="${2:?}"; shift 2 ;; *) die "record: unknown argument $1" ;; esac; done
  mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd -P)"
  require_fresh_context
  command -v asciinema >/dev/null 2>&1 || die "asciinema is not installed (brew install asciinema)"
  local cast="$OUT/M4.6-demo.cast" ts="$OUT/M4.6-demo-typescript.txt"
  local f
  for f in "$cast" "$OUT/M4.6-demo-marks.jsonl" "$OUT/M4.6-demo-phases.jsonl" "$OUT/M4.6-demo-probe.json"; do
    [[ ! -e "$f" ]] || die "$f exists — a retake needs a fresh --out-dir (or remove the previous take)"
  done
  asciinema rec -c "bash '$here/demo.sh' _session --out-dir '$OUT'" "$cast"
  node "$demo_extract" render-typescript --cast "$cast" --out "$ts"
  printf 'demo: recorded %s, typescript %s (+ samples/phases/probe/marks)\n' "$cast" "$ts" >&2
}

# --- extract -----------------------------------------------------------------
cmd_extract() {
  local head="" proxd=""
  while (($#)); do
    case "$1" in
      --head) head="${2:?}"; shift 2 ;;
      --proxd-current) proxd="${2:?}"; shift 2 ;;
      --out-dir) OUT="${2:?}"; shift 2 ;;
      *) die "extract: unknown argument $1" ;;
    esac
  done
  [[ -n "$head" && -n "$proxd" ]] || die "extract needs --head and --proxd-current"
  OUT="$(cd "$OUT" && pwd -P)"
  [[ -f "$(ctx_file)" && "$(ctx all_pass)" == true ]] || die "no all-PASS context in $OUT"
  [[ -f "$OUT/M4.6-demo-marks.jsonl" ]] || die "no marks — was the take recorded?"
  local seat since until tc sd sshv
  for seat in r k t; do
    since="$(ctx "bookmarks.since.$seat")"; tc="$(ctx "$seat.test_client")"; sd="$(ctx "$seat.state_dir")"; sshv="$(ctx "$seat.ssh")"
    local name; case "$seat" in r) name=mac-dev ;; k) name=odin-dev ;; t) name=frigg ;; esac
    until="$(bash "$run_m46" bookmark --seat "$name" --test-client "$tc" --state-dir "$sd" ${sshv:+--ssh "$sshv"} --hint "$since" | node -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).tail))')"
    node "$harvest" --test-client "$tc" --state-dir "$sd" --since "$since" --until "$until" ${sshv:+--ssh "$sshv"} --out "$OUT/M4.6-demo-audit-$name.jsonl"
    node -e 'const [f, seat, until] = process.argv.slice(1); const c = JSON.parse(require("fs").readFileSync(f, "utf8")); (c.bookmarks.until ??= {})[seat] = Number(until); require("fs").writeFileSync(f, JSON.stringify(c, null, 2) + "\n");' "$(ctx_file)" "$seat" "$until"
  done
  M46_LOG="$(ctx r.log)" M46_MARKS="$OUT/M4.6-demo-marks.jsonl" M46_SLICE="$OUT/M4.6-demo-mesh-log-mac-dev.txt" node --input-type=module -e "
import { readFileSync, writeFileSync } from 'node:fs';
import { isoUs, windowLines } from '$here/m46-common.mjs';
const marks = readFileSync(process.env.M46_MARKS, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
const at = (m) => isoUs(marks.find((x) => x.mark === m)?.iso);
const lo = at('session_start'), hi = at('session_end');
if (lo == null || hi == null) { console.error('demo: the marks lack session_start/session_end'); process.exit(2); }
writeFileSync(process.env.M46_SLICE, windowLines(readFileSync(process.env.M46_LOG, 'utf8'), lo - 60e6, hi + 30e6));
"
  local rc=0
  node "$demo_extract" judge --demo-dir "$OUT" --head "$head" --proxd-current "$proxd" || rc=$?
  return "$rc"
}

self_test() {
  bash -n "$0" || die "self-test: syntax error"
  local root; root="$(mktemp -d)"
  trap 'rm -rf "$root"' RETURN
  # The banner renders every option reason and the literal <uuid>.mesh.
  local out; out="$(banner /run/user/501/door.sock)"
  local needle
  for needle in "IdentityAgent" "IdentitiesOnly=yes" "ControlMaster=no" "BatchMode=yes" "alias limit" "$T_UUID.mesh" "$DEMO_FP"; do
    grep -qF "$needle" <<<"$out" || die "self-test: the banner is missing '$needle'"
  done
  grep -qF -- "-F /cfg -o IdentityAgent=/d.sock" <<<"$(ssh_opts /d.sock /k.pub /cfg)" || die "self-test: ssh_opts lost the config or the door"

  # Shims on PATH: ssh (-G, -O check, remote commands, the warm-up),
  # ssh-add, ssh-keygen, ifconfig, scutil; wg absent. A switch file flips the
  # tether down for the FAIL case.
  local bin="$root/bin"; mkdir -p "$bin"
  local door="$root/door.sock"
  python3 -c "import socket,sys; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1])" "$door"
  cat > "$bin/ssh" <<EOF
#!/usr/bin/env bash
args="\$*"
case "\$args" in
  *"-G $T_UUID.mesh"*) echo "identityagent $door"; exit 0 ;;
  *" -G "*|"-G "*) echo "hostname $T_UUID.mesh"; if [[ -f "$root/alias-uses-door" ]]; then echo "identityagent $door"; else echo "identityagent /tmp/operator-agent.sock"; fi; exit 0 ;;
  *"-O check"*) exit 255 ;;
  *"ssh-add -l"*) echo "256 $DEMO_FP demo (ED25519)"; exit 0 ;;
  *"query-audit"*) echo '[{"sequence":1,"event_kind":"grant.allowed","payload":{"grant_id":"$DEMO_GRANT","counted":true}}]'; exit 0 ;;
  *"date -u"*) echo 2026-09-21T20:00:00Z; exit 0 ;;
  *" true") exit 0 ;;
esac
exit 3
EOF
  cat > "$bin/ssh-add" <<EOF
#!/usr/bin/env bash
for fp in $DOOR_FPS; do echo "256 \$fp key (ED25519)"; done
EOF
  cat > "$bin/ssh-keygen" <<EOF
#!/usr/bin/env bash
echo "256 $DEMO_FP demo (ED25519)"
EOF
  cat > "$bin/ifconfig" <<EOF
#!/usr/bin/env bash
if [[ "\$1" == tether0 && -f "$root/tether-down" ]]; then echo "status: inactive"; else echo "status: active"; fi
EOF
  printf '#!/usr/bin/env bash\necho "* (Disconnected) home-vpn"\n' > "$bin/scutil"
  chmod +x "$bin"/*
  local log="$root/proxd.out.log"
  local now_iso; now_iso="$(iso_now)"
  printf '%s DEBUG mesh: path_report peer=%s direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-\n%s DEBUG mesh: path_report peer=%s direction=we_dialed path_kind=direct rtt_ms=2.0 relay_url=-\n' \
    "${now_iso%Z}000Z" "$K_HEX" "${now_iso%Z}000Z" "$T_HEX" > "$log"
  local runshim="$root/run.mjs"
  printf 'export default function run(argv) { const since = Number(/--since (\\d+)/.exec(argv.join(" "))[1]); const n = Math.max(0, Math.min(10000, 777 - since)); return { status: 0, stdout: JSON.stringify(Array.from({ length: n }, (_, i) => ({ sequence: since + 1 + i }))), stderr: "" }; }\n' > "$runshim"
  local common=(--demo-key "$root/demo.pub" --test-client tc --state-dir sd --log "$log" --k-ssh odin-dev --k-test-client ktc
    --k-state-dir ksd --k-agent-sock /run/user/1000/proxenos-m46-agent.sock --t-ssh frigg --t-test-client ttc --t-state-dir tsd
    --demo-since 24104 --tether-if tether0 --out-dir "$root/out")
  local probe_shim="$root/probe.mjs"; printf 'process.exit(0)\n' > "$probe_shim"
  PATH="$bin:$PATH" M46_RUN_SHIM="$runshim" M46_RTT_PROBE="$probe_shim" bash "$0" preflight "${common[@]}" >"$root/pf.out" 2>&1 \
    || die "self-test: a clean preflight failed: $(cat "$root/pf.out")"
  OUT="$root/out"
  [[ "$(ctx all_pass)" == true && "$(ctx bookmarks.since.k)" == 777 && "$(ctx bookmarks.since.t)" == 777 && "$(ctx bookmarks.t_sessions_after_since)" == 1 && "$(ctx uses_spent_before)" == 1 ]] || die "self-test: the context is wrong: $(cat "$(ctx_file)")"
  M46_CONTEXT_MAX_MIN=15 require_fresh_context || die "self-test: a fresh context was refused"
  # A stale context is refused by record's gate.
  node -e 'const f=process.argv[1]; const c=JSON.parse(require("fs").readFileSync(f,"utf8")); c.preflight_at="2026-01-01T00:00:00.000Z"; require("fs").writeFileSync(f, JSON.stringify(c));' "$(ctx_file)"
  if (require_fresh_context) 2>/dev/null; then die "self-test: a stale context was accepted"; fi
  # The tether down: FAIL, and NO context written.
  touch "$root/tether-down"
  if PATH="$bin:$PATH" M46_RUN_SHIM="$runshim" M46_RTT_PROBE="$probe_shim" bash "$0" preflight "${common[@]}" >"$root/pf2.out" 2>&1; then
    die "self-test: a preflight with the tether down passed"
  fi
  grep -q 'FAIL  the tether' "$root/pf2.out" || die "self-test: the tether check did not FAIL: $(cat "$root/pf2.out")"
  [[ ! -f "$(ctx_file)" ]] || die "self-test: a failed preflight left a context"
  rm -f "$root/tether-down"
  # An alias whose IdentityAgent is the door: FAIL before the warm-up.
  touch "$root/alias-uses-door"
  if PATH="$bin:$PATH" M46_RUN_SHIM="$runshim" M46_RTT_PROBE="$probe_shim" bash "$0" preflight "${common[@]}" >"$root/pf3.out" 2>&1; then
    die "self-test: a preflight whose remote reads sign through the door passed"
  fi
  grep -q 'FAIL  ssh to odin-dev does not sign through the door' "$root/pf3.out" || die "self-test: the door-alias check did not FAIL: $(cat "$root/pf3.out")"
  grep -q 'warm-up ssh core@T.mesh' "$root/pf3.out" && die "self-test: the warm-up ran after a FAIL"
  rm -f "$root/alias-uses-door"
  # mark: the probe's {mark, iso, unix} shape.
  mark sign2 0
  node -e 'const l=require("fs").readFileSync(process.argv[1],"utf8").trim().split("\n").map(JSON.parse); if (l[0].mark!=="sign2"||l[0].exit!==0||!l[0].iso) throw new Error("mark "+JSON.stringify(l));' "$OUT/M4.6-demo-marks.jsonl"
  echo "demo self-test: OK (syntax; the banner; a clean shimmed preflight writes the context + bookmarks, T read twice over the mesh; a stale context is refused; the tether down FAILs and writes no context; an alias signing through the door FAILs before the warm-up; marks in the probe's shape)"
}

sub="${1:-}"
[[ -n "$sub" ]] && shift || true
case "$sub" in
  preflight) cmd_preflight "$@" ;;
  record) cmd_record "$@" ;;
  extract) cmd_extract "$@" ;;
  _session) cmd_session "$@" ;;
  --self-test) self_test ;;
  *) die "usage: demo.sh preflight|record|extract ... | --self-test" ;;
esac
