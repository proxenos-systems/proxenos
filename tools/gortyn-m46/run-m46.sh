#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 — the M4.6 collection runner (the run-m34.sh mould). One
# collection act per invocation; none computes a verdict.
#
#   run-m46.sh bookmark --seat <mac-dev|odin-dev|x|frigg> --test-client PATH
#              --state-dir DIR [--ssh TARGET] [--hint SEQ]
#       Print the seat's audit-chain TAIL as one JSON line {seat, tail, at}:
#       a harvest's --since/--until and the demo's since_* bookmarks. Paged
#       (`query-audit` answers oldest-first, 10 000 rows a page, so one read
#       returns the chain's HEAD); --hint (a sequence known to exist, e.g. the
#       previous bookmark) skips the pages below it.
#
#   run-m46.sh harvest --seat <mac-dev|odin-dev|x|frigg> --window <w1|w2>
#              --since SEQ --until SEQ --head SHA --proxd-current SHORT
#              --test-client PATH --state-dir DIR [--ssh TARGET]
#              --evidence FILE [--evidence FILE ...] [--witness FILE ...]
#              [--out DIR]
#       ONE harvest per seat per WINDOW, taken after the window's last leg:
#       the seat's audit log over --since (exclusive) .. --until (inclusive,
#       REQUIRED — every read appends rows of its own, so "to the end" is a
#       moving target) with harvest-m34.mjs (paged, all kinds, contiguous);
#       the leg payloads collected on that seat copied by their FINAL M4.6-*
#       basename; os/kernel/ssh probed; the tools revision observed (`git`
#       HEAD + a clean tree outside the transcripts dir); the sidecar
#       M4.6-<seat>-<window>-run.json written LAST. --evidence files are
#       claimed by the sidecar; --witness files (the log slices, the ping
#       series) are copied but stand OUTSIDE the partition. Refuses to
#       overwrite an existing seat-window sidecar (delete it to redo).
#
#   run-m46.sh frigg-flip --phase <revert|rearm|scan>
#              (--transcript FILE --exit-code N | -- CMD [ARG ...]) [--out DIR]
#       File one frigg-reopen transcript as M4.6-frigg-flip-<phase>.txt with
#       a header line carrying the phase, the capture stamps and the exit
#       code. revert/rearm run IN A HELD TMUX ON FRIGG (runbook §1), so they
#       are the operator's pane capture + the exit the script reported
#       (`captured_by=operator`); the scan runs from another box, so this
#       runs it (`-- tools/fleet/scan-ssh-exposure.sh --expect-loopback …`),
#       tees it, and records its exit itself (`captured_by=run-m46`). The
#       frigg w1 harvest claims all three (--evidence).
#
#   run-m46.sh ceremonies --which <a|b> --artifact FILE [--artifact FILE ...]
#              [--tools FILE] [--out DIR]
#       Import a ceremony's artifacts under M4.6-ceremony-<which>-* (and the
#       H0 ceremony-tools file as M4.6-ceremonies-tools.txt) and write the
#       sidecar M4.6-ceremonies-<which>-run.json listing them.
#
#   run-m46.sh --self-test        # hermetic; shimmed harvest + probes
#
# Never edits a landed instrument: the all-kinds harvest and its refusals are
# tools/gortyn-m34/harvest-m34.mjs, reused verbatim.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
harvest="${M46_HARVEST_OVERRIDE:-$repo_root/tools/gortyn-m34/harvest-m34.mjs}"
js_runtime="$(command -v node || command -v bun || true)"
default_out="$repo_root/docs/prds/gortyn/results/transcripts"

die() { printf 'run-m46: %s\n' "$*" >&2; exit 2; }
now_iso() { date -u +%Y-%m-%dT%H:%M:%SZ; }

[[ -n "$js_runtime" ]] || die "neither node nor bun on PATH"

sub="${1:-}"
[[ -n "$sub" ]] && shift || true

# --- probes (each sub-probe may be absent on the other OS; the line exits 0) --
probe() { # $1 = ssh target or "", $2 = command
  local target="$1" cmd="$2"
  if [[ -n "$target" ]]; then ssh -o BatchMode=yes "$target" "$cmd"; else /bin/sh -c "$cmd"; fi
}

# The tools revision that collected the evidence: HEAD, and whether the tree
# is clean OUTSIDE the transcripts dir (new evidence lands there by design).
tools_head() { git -C "$repo_root" rev-parse HEAD; }
tools_dirty_json() {
  git -C "$repo_root" status --porcelain -- . ':(exclude)docs/prds/gortyn/results/transcripts' \
    | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").split("\n").filter(Boolean)))'
}

cmd_bookmark() {
  local seat="" test_client="" state_dir="" ssh_target="" hint=0
  while (($#)); do
    case "$1" in
      --seat) seat="${2:?}"; shift 2 ;;
      --test-client) test_client="${2:?}"; shift 2 ;;
      --state-dir) state_dir="${2:?}"; shift 2 ;;
      --ssh) ssh_target="${2:?}"; shift 2 ;;
      --hint) hint="${2:?}"; shift 2 ;;
      *) die "bookmark: unknown argument $1" ;;
    esac
  done
  case "$seat" in mac-dev|odin-dev|x|frigg) ;; *) die "--seat must be mac-dev|odin-dev|x|frigg" ;; esac
  : "${test_client:?--test-client is required}" "${state_dir:?--state-dir is required}"
  [[ "$hint" =~ ^[0-9]+$ ]] || die "--hint must be a decimal"
  M46_SEAT="$seat" M46_TC="$test_client" M46_SD="$state_dir" M46_SSH="$ssh_target" M46_HINT="$hint" M46_RUN_SHIM="${M46_RUN_SHIM:-}" \
    "$js_runtime" --input-type=module -e "
import { tailSequence } from '$here/m46-common.mjs';
const e = process.env;
const run = e.M46_RUN_SHIM ? (await import(e.M46_RUN_SHIM)).default : undefined;
const tail = tailSequence({ testClient: e.M46_TC, stateDir: e.M46_SD, ssh: e.M46_SSH || null, hint: Number(e.M46_HINT) }, run ? { run } : {});
process.stdout.write(JSON.stringify({ seat: e.M46_SEAT, tail, at: new Date().toISOString() }) + '\n');
"
}

cmd_harvest() {
  local seat="" window="" since="" until_seq="" head="" proxd="" test_client="" state_dir="" ssh_target="" out="$default_out"
  local evidence=() witness=()
  while (($#)); do
    case "$1" in
      --seat) seat="${2:?}"; shift 2 ;;
      --window) window="${2:?}"; shift 2 ;;
      --since) since="${2:?}"; shift 2 ;;
      --until) until_seq="${2:?}"; shift 2 ;;
      --head) head="${2:?}"; shift 2 ;;
      --proxd-current) proxd="${2:?}"; shift 2 ;;
      --test-client) test_client="${2:?}"; shift 2 ;;
      --state-dir) state_dir="${2:?}"; shift 2 ;;
      --ssh) ssh_target="${2:?}"; shift 2 ;;
      --evidence) evidence+=("${2:?}"); shift 2 ;;
      --witness) witness+=("${2:?}"); shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      *) die "harvest: unknown argument $1" ;;
    esac
  done
  case "$seat" in mac-dev|odin-dev|x|frigg) ;; *) die "--seat must be mac-dev|odin-dev|x|frigg" ;; esac
  case "$window" in w1|w2) ;; *) die "--window must be w1|w2 (one harvest per seat per window)" ;; esac
  : "${since:?--since is required}" "${until_seq:?--until is required}" "${head:?--head is required}" \
    "${proxd:?--proxd-current is required}" "${test_client:?--test-client is required}" "${state_dir:?--state-dir is required}"
  [[ "$since" =~ ^[0-9]+$ && "$until_seq" =~ ^[0-9]+$ && "$until_seq" -gt "$since" ]] || die "--since/--until must be decimals with --until > --since"
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] || die "--head must be the FULL 40-char sha"
  [[ ${#proxd} -ge 7 && "$head" == "$proxd"* ]] || die "--proxd-current must be a >=7-char prefix of --head"
  ((${#evidence[@]} > 0)) || die "at least one --evidence file (a leg payload collected on this seat)"

  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  local prefix="M4.6-$seat-$window"
  [[ ! -e "$out/$prefix-run.json" ]] || die "$prefix-run.json already exists — one harvest per seat per window (delete it and its payloads to redo)"
  local stage; stage="$(mktemp -d)"
  local started; started="$(now_iso)"
  local files=("$prefix-audit.jsonl")

  # Evidence payloads: named by their FINAL M4.6-* basename, never a sidecar,
  # never already on disk under another claim.
  local f base
  for f in "${evidence[@]}"; do
    [[ -s "$f" ]] || die "evidence file missing or empty: $f"
    base="$(basename "$f")"
    [[ "$base" == M4.6-* && "$base" != *-run.json ]] || die "an evidence file must be a M4.6-* payload, never a sidecar: $base"
    cp "$f" "$stage/$base"; files+=("$base")
  done
  # Witness payloads (log slices, ping): copied, but NOT claimed.
  for f in ${witness[@]+"${witness[@]}"}; do
    [[ -s "$f" ]] || die "witness file missing or empty: $f"
    base="$(basename "$f")"
    [[ "$base" == M4.6-* ]] || die "a witness file must be a M4.6-* basename: $base"
  done

  local harvest_args=(--test-client "$test_client" --state-dir "$state_dir" --since "$since" --until "$until_seq" --out "$stage/$prefix-audit.jsonl")
  [[ -n "$ssh_target" ]] && harvest_args+=(--ssh "$ssh_target")
  "$js_runtime" "$harvest" "${harvest_args[@]}"

  local first last
  first="$(head -n 1 "$stage/$prefix-audit.jsonl" | "$js_runtime" -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).sequence))')"
  last="$(tail -n 1 "$stage/$prefix-audit.jsonl" | "$js_runtime" -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).sequence))')"

  local os_v kernel_v ssh_v
  os_v="$(probe "$ssh_target" 'uname -s; (. /etc/os-release && printf " %s" "$PRETTY_NAME") 2>/dev/null; (sw_vers -productVersion 2>/dev/null | sed "s/^/ macOS /"); true' | tr '\n' ' ' | sed 's/ *$//')"
  kernel_v="$(probe "$ssh_target" 'uname -sr')"
  ssh_v="$(probe "$ssh_target" 'ssh -V 2>&1' | head -n 1)"
  : "${os_v:?os probe printed nothing}" "${kernel_v:?kernel probe printed nothing}" "${ssh_v:?ssh probe printed nothing}"

  local files_json dirty_json thead
  files_json="$(printf '%s\n' "${files[@]}" | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").trim().split("\n")))')"
  dirty_json="$(tools_dirty_json)"
  thead="$(tools_head)"
  "$js_runtime" -e '
const [seat, window, os, kernel, ssh, proxd, head, started, ended, first, last, files, thead, dirty] = process.argv.slice(1);
const d = JSON.parse(dirty);
process.stdout.write(JSON.stringify({ leg: `${seat}-${window}`, seat, window, host: seat, os, kernel, ssh, proxd_current: proxd, head, started, ended, sequence_range: [Number(first), Number(last)], tools_head: thead, tools_tree_clean: d.length === 0, tools_dirty: d, evidence_files: JSON.parse(files) }, null, 2) + "\n");
' "$seat" "$window" "$os_v" "$kernel_v" "$ssh_v" "$proxd" "$head" "$started" "$(now_iso)" "$first" "$last" "$files_json" "$thead" "$dirty_json" > "$stage/$prefix-run.json"

  for f in "${files[@]}"; do cp "$stage/$f" "$out/$f"; done
  for f in ${witness[@]+"${witness[@]}"}; do cp "$f" "$out/$(basename "$f")"; done
  cp "$stage/$prefix-run.json" "$out/$prefix-run.json"
  rm -rf "$stage"
  echo "== collected $seat $window ($first..$last) =="
  ls -l "$out/$prefix"* 2>/dev/null || true
}

cmd_frigg_flip() {
  local phase="" transcript="" exit_code="" out="$default_out" cmd=()
  while (($#)); do
    case "$1" in
      --phase) phase="${2:?}"; shift 2 ;;
      --transcript) transcript="${2:?}"; shift 2 ;;
      --exit-code) exit_code="${2:?}"; shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      --) shift; cmd=("$@"); break ;;
      *) die "frigg-flip: unknown argument $1" ;;
    esac
  done
  case "$phase" in revert|rearm|scan) ;; *) die "--phase must be revert|rearm|scan" ;; esac
  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  local dest="$out/M4.6-frigg-flip-$phase.txt"
  [[ ! -e "$dest" ]] || die "$dest already exists"
  local body; body="$(mktemp)"
  local t_start t_end captured_by
  if ((${#cmd[@]} > 0)); then
    [[ -z "$transcript" && -z "$exit_code" ]] || die "either -- CMD or --transcript/--exit-code, not both"
    [[ "$phase" == scan ]] || die "only the scan runs here; revert/rearm run in the held tmux on frigg (--transcript + --exit-code)"
    t_start="$(now_iso)"
    set +e; "${cmd[@]}" 2>&1 | tee "$body"; exit_code="${PIPESTATUS[0]}"; set -e
    t_end="$(now_iso)"; captured_by="run-m46"
  else
    [[ -s "$transcript" ]] || die "--transcript must be a non-empty file"
    [[ "$exit_code" =~ ^[0-9]+$ ]] || die "--exit-code must be the decimal exit the script reported"
    cp "$transcript" "$body"
    t_start="$(now_iso)"; t_end="$t_start"; captured_by="operator"
  fi
  { printf '# M4.6 frigg-flip phase=%s captured_by=%s t_start=%s t_end=%s exit=%s\n' "$phase" "$captured_by" "$t_start" "$t_end" "$exit_code"; cat "$body"; } > "$dest"
  rm -f "$body"
  echo "== filed $dest (exit=$exit_code) =="
}

cmd_ceremonies() {
  local which="" out="$default_out" tools=""; local artifacts=()
  while (($#)); do
    case "$1" in
      --which) which="${2:?}"; shift 2 ;;
      --artifact) artifacts+=("${2:?}"); shift 2 ;;
      --tools) tools="${2:?}"; shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      *) die "ceremonies: unknown argument $1" ;;
    esac
  done
  case "$which" in a|b) ;; *) die "--which must be a or b" ;; esac
  ((${#artifacts[@]} > 0)) || die "at least one --artifact"
  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  [[ ! -e "$out/M4.6-ceremonies-$which-run.json" ]] || die "M4.6-ceremonies-$which-run.json already exists"
  local started; started="$(now_iso)"
  local imported=() f base
  for f in "${artifacts[@]}"; do
    [[ -s "$f" ]] || die "artifact missing or empty: $f"
    base="$(basename "$f")"
    [[ "$base" == M4.6-ceremony-"$which"-* ]] || die "an artifact must be a M4.6-ceremony-$which-* basename: $base"
    imported+=("$base")
  done
  if [[ -n "$tools" ]]; then
    [[ -s "$tools" && "$(basename "$tools")" == M4.6-ceremonies-tools.txt ]] || die "--tools must be a non-empty M4.6-ceremonies-tools.txt"
    imported+=("M4.6-ceremonies-tools.txt")
  fi
  for f in "${artifacts[@]}"; do cp "$f" "$out/$(basename "$f")"; done
  [[ -n "$tools" ]] && cp "$tools" "$out/M4.6-ceremonies-tools.txt"
  local files_json dirty_json thead
  files_json="$(printf '%s\n' "${imported[@]}" | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").trim().split("\n")))')"
  dirty_json="$(tools_dirty_json)"; thead="$(tools_head)"
  "$js_runtime" -e '
const [which, started, ended, files, thead, dirty] = process.argv.slice(1);
const d = JSON.parse(dirty);
process.stdout.write(JSON.stringify({ leg: "ceremony-" + which, started, ended, tools_head: thead, tools_tree_clean: d.length === 0, tools_dirty: d, evidence_files: JSON.parse(files) }, null, 2) + "\n");
' "$which" "$started" "$(now_iso)" "$files_json" "$thead" "$dirty_json" > "$out/M4.6-ceremonies-$which-run.json"
  echo "== imported ceremony $which (${#imported[@]} files) =="
}

self_test() {
  local root; root="$(mktemp -d)"
  trap 'rm -rf "$root"' RETURN
  # A shimmed harvest that writes a two-row jsonl regardless of args.
  local shim="$root/harvest.cjs"
  cat > "$shim" <<'EOF'
const fs = require("node:fs");
const out = process.argv[process.argv.indexOf("--out") + 1];
fs.writeFileSync(out, JSON.stringify({sequence: 41, event_kind: "agent.request", payload: {presenting_endpoint_id: ""}}) + "\n" + JSON.stringify({sequence: 42, event_kind: "agent.connection_closed", payload: {presenting_endpoint_id: ""}}) + "\n");
process.stderr.write("shim harvest ok\n");
EOF
  local ev="$root/M4.6-g5-driver.json"; echo '{"leg":"g5"}' > "$ev"
  local wit="$root/M4.6-g5-mesh-log-mac-dev.txt"; echo "log" > "$wit"
  local out="$root/out"
  local head=0123456789abcdef0123456789abcdef01234567
  M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest \
    --seat mac-dev --window w1 --since 40 --until 42 --head "$head" --proxd-current 0123456 \
    --test-client tc --state-dir sd --evidence "$ev" --witness "$wit" --out "$out" >/dev/null

  [[ -f "$out/M4.6-mac-dev-w1-audit.jsonl" ]] || die "self-test: no audit jsonl"
  [[ -f "$out/M4.6-mac-dev-w1-run.json" ]] || die "self-test: no sidecar"
  "$js_runtime" -e '
const s = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
if (!s.evidence_files.includes("M4.6-mac-dev-w1-audit.jsonl")) throw new Error("sidecar missing the harvest");
if (!s.evidence_files.includes("M4.6-g5-driver.json")) throw new Error("sidecar missing the evidence payload");
if (s.evidence_files.includes("M4.6-g5-mesh-log-mac-dev.txt")) throw new Error("a witness must NOT be in evidence_files");
if (s.sequence_range[0] !== 41 || s.sequence_range[1] !== 42) throw new Error("wrong sequence range");
if (s.window !== "w1" || s.seat !== "mac-dev") throw new Error("seat/window not recorded");
if (!/^[0-9a-f]{40}$/.test(s.tools_head) || typeof s.tools_tree_clean !== "boolean") throw new Error("the tools revision is not OBSERVED");
' "$out/M4.6-mac-dev-w1-run.json"
  [[ -f "$out/M4.6-g5-mesh-log-mac-dev.txt" ]] || die "self-test: the witness was not copied"

  # Refusals: a second w1 harvest of the seat; --until <= --since; a short
  # head; a missing --window; a sidecar passed as evidence.
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --window w1 --since 40 --until 42 \
      --head "$head" --proxd-current 0123456 --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: an overwrite of the mac-dev w1 harvest was not refused"
  fi
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --window w2 --since 42 --until 41 \
      --head "$head" --proxd-current 0123456 --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: --until <= --since was not refused"
  fi
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --window w2 --since 40 --until 42 \
      --head short --proxd-current short --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: a short head was not refused"
  fi
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --since 40 --until 42 \
      --head "$head" --proxd-current 0123456 --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: a harvest without --window was not refused"
  fi
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat odin-dev --window w1 --since 40 --until 42 \
      --head "$head" --proxd-current 0123456 --test-client tc --state-dir sd --evidence "$out/M4.6-mac-dev-w1-run.json" --out "$out" 2>/dev/null; then
    die "self-test: a sidecar passed as evidence was not refused"
  fi

  # bookmark: paged to a SHORT page through a shimmed runner.
  local runshim="$root/run.mjs"
  cat > "$runshim" <<'EOF'
export default function run(argv) {
  const since = Number(/--since (\d+)/.exec(argv.join(" "))[1]);
  const n = Math.max(0, Math.min(10000, 12345 - since));
  return { status: 0, stdout: JSON.stringify(Array.from({ length: n }, (_, i) => ({ sequence: since + 1 + i }))), stderr: "" };
}
EOF
  local bm; bm="$(M46_RUN_SHIM="$runshim" bash "$here/run-m46.sh" bookmark --seat mac-dev --test-client tc --state-dir sd)"
  "$js_runtime" -e 'const b = JSON.parse(process.argv[1]); if (b.tail !== 12345 || b.seat !== "mac-dev") throw new Error("bookmark " + process.argv[1]);' "$bm"

  # frigg-flip: the scan runs HERE and its exit is recorded; revert is an
  # operator capture with its reported exit; revert via `--` is refused.
  bash "$here/run-m46.sh" frigg-flip --phase scan --out "$out" -- sh -c 'echo frigg loopback; exit 0' >/dev/null
  head -n 1 "$out/M4.6-frigg-flip-scan.txt" | grep -q 'captured_by=run-m46 .* exit=0$' || die "self-test: the scan's exit was not recorded by the runner"
  echo "revert transcript" > "$root/rv.txt"
  bash "$here/run-m46.sh" frigg-flip --phase revert --transcript "$root/rv.txt" --exit-code 0 --out "$out" >/dev/null
  head -n 1 "$out/M4.6-frigg-flip-revert.txt" | grep -q 'captured_by=operator .* exit=0$' || die "self-test: the revert header is wrong"
  if bash "$here/run-m46.sh" frigg-flip --phase rearm --out "$out" -- true 2>/dev/null; then
    die "self-test: a rearm run from here (not frigg's tmux) was not refused"
  fi

  # ceremonies: artifacts + the tools file, the sidecar observed.
  echo '{"epoch":24}' > "$root/M4.6-ceremony-a-request.json"
  echo 'mesh-root sha256 …' > "$root/M4.6-ceremonies-tools.txt"
  bash "$here/run-m46.sh" ceremonies --which a --artifact "$root/M4.6-ceremony-a-request.json" --tools "$root/M4.6-ceremonies-tools.txt" --out "$out" >/dev/null
  "$js_runtime" -e '
const s = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
if (s.evidence_files.length !== 2 || !s.evidence_files.includes("M4.6-ceremonies-tools.txt")) throw new Error("ceremony files " + JSON.stringify(s.evidence_files));
if (!s.ended || !/^[0-9a-f]{40}$/.test(s.tools_head)) throw new Error("ceremony sidecar incomplete");
' "$out/M4.6-ceremonies-a-run.json"

  echo "run-m46 self-test: OK (per-window harvest sidecar + witness partition, five refusals, the paged bookmark, frigg-flip exit capture, ceremonies)"
}

case "$sub" in
  bookmark) cmd_bookmark "$@" ;;
  harvest) cmd_harvest "$@" ;;
  frigg-flip) cmd_frigg_flip "$@" ;;
  ceremonies) cmd_ceremonies "$@" ;;
  --self-test) self_test ;;
  *) die "usage: run-m46.sh bookmark|harvest|frigg-flip|ceremonies ... | --self-test" ;;
esac
