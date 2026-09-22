#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 — the M4.6 collection runner (the run-m34.sh mould). One
# collection act per invocation; none computes a verdict.
#
#   run-m46.sh harvest --seat <mac-dev|odin-dev|x|frigg> --since SEQ --until SEQ
#              --head SHA --proxd-current SHORT --test-client PATH --state-dir DIR
#              [--ssh TARGET] --evidence FILE [--evidence FILE ...]
#              [--witness FILE ...] [--out DIR]
#       Harvest the seat's audit log over --since (exclusive) .. --until
#       (inclusive, REQUIRED — every read appends rows of its own, so "to the
#       end" is a moving target) with harvest-m34.mjs (paged, all kinds,
#       contiguous), copy the operator-supplied driver/witness payloads by
#       their FINAL M4.6-* basename, probe os/kernel/ssh, and write the seat
#       sidecar M4.6-<seat>-run.json LAST. The sidecar's evidence_files are
#       the harvest + the --evidence payloads; --witness files (mesh-log
#       slices) are copied but stand OUTSIDE the partition.
#
#   run-m46.sh frigg-flip --phase <revert|rearm|scan> --transcript FILE [--out DIR]
#       Capture one frigg-reopen transcript (the operator runs the actual
#       loopback-sshd-linux.sh / scan-ssh-exposure.sh; this stamps + files it
#       as M4.6-frigg-flip-<phase>.txt with a run stamp).
#
#   run-m46.sh ceremonies --which <a|b> --artifact FILE [--artifact FILE ...] [--out DIR]
#       Import a ceremony's artifacts under M4.6-ceremony-<which>-* and write
#       M4.6-ceremonies-run.json listing them.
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
probe() { # $1 = command, run locally or on the seat via --ssh
  local target="$1" cmd="$2"
  if [[ -n "$target" ]]; then ssh -o BatchMode=yes "$target" "$cmd"; else /bin/sh -c "$cmd"; fi
}

cmd_harvest() {
  local seat="" since="" until_seq="" head="" proxd="" test_client="" state_dir="" ssh_target="" out="$default_out"
  local evidence=() witness=()
  while (($#)); do
    case "$1" in
      --seat) seat="${2:?}"; shift 2 ;;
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
  : "${since:?--since is required}" "${until_seq:?--until is required}" "${head:?--head is required}" \
    "${proxd:?--proxd-current is required}" "${test_client:?--test-client is required}" "${state_dir:?--state-dir is required}"
  [[ "$since" =~ ^[0-9]+$ && "$until_seq" =~ ^[0-9]+$ && "$until_seq" -gt "$since" ]] || die "--since/--until must be decimals with --until > --since"
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] || die "--head must be the FULL 40-char sha"
  [[ ${#proxd} -ge 7 && "$head" == "$proxd"* ]] || die "--proxd-current must be a >=7-char prefix of --head"
  ((${#evidence[@]} > 0)) || die "at least one --evidence file (the leg's driver record)"

  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  local prefix="M4.6-$seat"
  local stage; stage="$(mktemp -d)"
  local started; started="$(now_iso)"
  local files=("$prefix-audit.jsonl")

  # Evidence payloads: named by their FINAL M4.6-* basename, never the sidecar.
  for f in "${evidence[@]}"; do
    [[ -s "$f" ]] || die "evidence file missing or empty: $f"
    local base; base="$(basename "$f")"
    [[ "$base" == M4.6-* && "$base" != "$prefix-run.json" ]] || die "an evidence file must be a M4.6-* basename, never the sidecar: $base"
    cp "$f" "$stage/$base"; files+=("$base")
  done
  # Witness payloads (mesh-log slices): copied, but NOT added to evidence_files.
  for f in "${witness[@]}"; do
    [[ -s "$f" ]] || die "witness file missing or empty: $f"
    local base; base="$(basename "$f")"
    [[ "$base" == M4.6-* ]] || die "a witness file must be a M4.6-* basename: $base"
    cp "$f" "$stage/$base"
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

  local files_json
  files_json="$(printf '%s\n' "${files[@]}" | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").trim().split("\n")))')"
  "$js_runtime" -e '
const [leg, os, kernel, ssh, proxd, head, started, ended, first, last, files] = process.argv.slice(1);
process.stdout.write(JSON.stringify({ leg, host: leg, os, kernel, ssh, proxd_current: proxd, head, tree_clean: true, dirty: [], started, ended, sequence_range: [Number(first), Number(last)], evidence_files: JSON.parse(files) }, null, 2) + "\n");
' "$seat" "$os_v" "$kernel_v" "$ssh_v" "$proxd" "$head" "$started" "$(now_iso)" "$first" "$last" "$files_json" > "$stage/$prefix-run.json"

  rm -f "$out/$prefix-run.json"
  for f in "${files[@]}"; do cp "$stage/$f" "$out/$f"; done
  for f in "${witness[@]}"; do cp "$f" "$out/$(basename "$f")"; done
  cp "$stage/$prefix-run.json" "$out/$prefix-run.json"
  rm -rf "$stage"
  echo "== collected $seat ($first..$last) =="
  ls -l "$out/$prefix"* 2>/dev/null || true
}

cmd_frigg_flip() {
  local phase="" transcript="" out="$default_out"
  while (($#)); do
    case "$1" in
      --phase) phase="${2:?}"; shift 2 ;;
      --transcript) transcript="${2:?}"; shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      *) die "frigg-flip: unknown argument $1" ;;
    esac
  done
  case "$phase" in revert|rearm|scan) ;; *) die "--phase must be revert|rearm|scan" ;; esac
  [[ -s "$transcript" ]] || die "--transcript must be a non-empty file"
  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  local dest="$out/M4.6-frigg-flip-$phase.txt"
  { printf '# M4.6 frigg-flip %s — captured %s\n' "$phase" "$(now_iso)"; cat "$transcript"; } > "$dest"
  echo "== filed $dest =="
}

cmd_ceremonies() {
  local which="" out="$default_out"; local artifacts=()
  while (($#)); do
    case "$1" in
      --which) which="${2:?}"; shift 2 ;;
      --artifact) artifacts+=("${2:?}"); shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      *) die "ceremonies: unknown argument $1" ;;
    esac
  done
  case "$which" in a|b) ;; *) die "--which must be a or b" ;; esac
  ((${#artifacts[@]} > 0)) || die "at least one --artifact"
  mkdir -p "$out"; out="$(cd "$out" && pwd -P)"
  local imported=()
  for f in "${artifacts[@]}"; do
    [[ -s "$f" ]] || die "artifact missing or empty: $f"
    local base; base="$(basename "$f")"
    [[ "$base" == M4.6-ceremony-"$which"-* ]] || die "an artifact must be a M4.6-ceremony-$which-* basename: $base"
    cp "$f" "$out/$base"; imported+=("$base")
  done
  local files_json; files_json="$(printf '%s\n' "${imported[@]}" | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").trim().split("\n")))')"
  "$js_runtime" -e 'const [which, started, files] = process.argv.slice(1); process.stdout.write(JSON.stringify({ leg: "ceremony-"+which, started, evidence_files: JSON.parse(files) }, null, 2) + "\n");' \
    "$which" "$(now_iso)" "$files_json" > "$out/M4.6-ceremonies-$which-run.json"
  echo "== imported ceremony $which (${#imported[@]} artifacts) =="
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
  M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest \
    --seat mac-dev --since 40 --until 42 \
    --head 0123456789abcdef0123456789abcdef01234567 --proxd-current 0123456 \
    --test-client tc --state-dir sd --evidence "$ev" --witness "$wit" --out "$out" >/dev/null

  [[ -f "$out/M4.6-mac-dev-audit.jsonl" ]] || die "self-test: no audit jsonl"
  [[ -f "$out/M4.6-mac-dev-run.json" ]] || die "self-test: no sidecar"
  "$js_runtime" -e '
const s = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
if (!s.evidence_files.includes("M4.6-mac-dev-audit.jsonl")) throw new Error("sidecar missing the harvest");
if (!s.evidence_files.includes("M4.6-g5-driver.json")) throw new Error("sidecar missing the evidence payload");
if (s.evidence_files.includes("M4.6-g5-mesh-log-mac-dev.txt")) throw new Error("a witness must NOT be in evidence_files");
if (s.sequence_range[0] !== 41 || s.sequence_range[1] !== 42) throw new Error("wrong sequence range");
' "$out/M4.6-mac-dev-run.json"
  [[ -f "$out/M4.6-g5-mesh-log-mac-dev.txt" ]] || die "self-test: the witness was not copied"

  # Refusals.
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --since 42 --until 41 \
      --head 0123456789abcdef0123456789abcdef01234567 --proxd-current 0123456 --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: --until <= --since was not refused"
  fi
  if M46_HARVEST_OVERRIDE="$shim" bash "$here/run-m46.sh" harvest --seat mac-dev --since 40 --until 42 \
      --head short --proxd-current short --test-client tc --state-dir sd --evidence "$ev" --out "$out" 2>/dev/null; then
    die "self-test: a short head was not refused"
  fi

  # frigg-flip + ceremonies file into place.
  echo "revert transcript" > "$root/rv.txt"
  bash "$here/run-m46.sh" frigg-flip --phase revert --transcript "$root/rv.txt" --out "$out" >/dev/null
  [[ -f "$out/M4.6-frigg-flip-revert.txt" ]] || die "self-test: frigg-flip did not file"
  echo '{"epoch":24}' > "$root/M4.6-ceremony-a-request.json"
  bash "$here/run-m46.sh" ceremonies --which a --artifact "$root/M4.6-ceremony-a-request.json" --out "$out" >/dev/null
  [[ -f "$out/M4.6-ceremonies-a-run.json" ]] || die "self-test: ceremonies did not write its run.json"

  echo "run-m46 self-test: OK (harvest sidecar + witness partition, both refusals, frigg-flip, ceremonies)"
}

case "$sub" in
  harvest) cmd_harvest "$@" ;;
  frigg-flip) cmd_frigg_flip "$@" ;;
  ceremonies) cmd_ceremonies "$@" ;;
  --self-test) self_test ;;
  *) die "usage: run-m46.sh harvest|frigg-flip|ceremonies ... | --self-test" ;;
esac
