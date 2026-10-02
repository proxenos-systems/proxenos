#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# S2 guest driver: one stage per `recipe launch --exec` step. Each stage logs
# to $OUT/<stage>.log and appends `STAGE <name> <PASS|FAIL> <secs>` to
# $OUT/stages.txt. Idempotent; nothing is deleted to reset.
set -u
OUT=${OUT:-/workspace/.hermes-daily/s2-out}
mkdir -p "$OUT" /harness/bin
# rustup's homes default from HOME=/harness. Before `wire` makes the symlinks,
# the tools are reachable only through ~/.cargo/bin; after it, the recipe's own
# PATH is what every stage sees.
[ -e /harness/.local/bin/cargo ] || export PATH=/harness/.cargo/bin:$PATH
ZIGENV="CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/harness/bin/zigcc CC=/harness/bin/zigcc AR=/harness/bin/zigar"

stage() {  # stage <name> <shell snippet>
  name=$1; shift; t0=$(date +%s)
  if sh -c "$1" >"$OUT/$name.log" 2>&1; then r=PASS; else r=FAIL; fi
  line="STAGE $name $r $(( $(date +%s) - t0 )) $(date -u +%FT%TZ)"
  echo "$line" >>"$OUT/stages.txt"; echo "$line"; grep -E "^(error|warning: build failed)|STAGE|^test result|^ *(Finished|Summary)" "$OUT/$name.log" | cut -c1-300 | tail -n 15
  [ "$r" = PASS ]
}

case "$1" in
probe) stage 00-probe '
  set -x; uname -a; cat /etc/debian_version; nproc; head -3 /proc/meminfo
  df -h / /run /harness /workspace; mount | grep -E " /(run|harness|workspace|tmp) "
  for t in cc gcc ld clang python3 kill tmux curl git; do printf "%s: " $t; command -v $t || echo none; done
  env | sort | grep -vE "KEY|TOKEN|SECRET"; ls /harness/.hermes/bin' ;;

rustup) stage 01-rustup '
  set -e
  [ -x /harness/rustup-init ] || { curl -fsSLo /harness/rustup-init.part https://static.rust-lang.org/rustup/dist/aarch64-unknown-linux-gnu/rustup-init; chmod +x /harness/rustup-init.part; mv /harness/rustup-init.part /harness/rustup-init; }
  /harness/rustup-init -y --profile minimal --default-toolchain stable --no-modify-path
  rustc -V; cargo -V; du -sh /harness/.rustup /harness/.cargo' ;;

zig) stage 02-zig '
  set -e
  UV=/harness/.hermes/bin/uv
  [ -x /harness/zig-venv/bin/python ] || $UV venv --python 3.11 /harness/zig-venv
  $UV pip install --python /harness/zig-venv/bin/python ziglang
  /harness/zig-venv/bin/python -m ziglang version
  cat >/harness/bin/zigcc <<"EOF"
#!/bin/sh
# rustc and cc-rs pass flags zig cc rejects: drop the aarch64 erratum flag and
# the rust-triple --target; zig ships libunwind, not libgcc_s.
for a in "$@"; do
  shift
  case "$a" in
    -Wl,--fix-cortex-a53-843419|--target=*) ;;
    -lgcc_s) set -- "$@" -lunwind ;;
    *) set -- "$@" "$a" ;;
  esac
done
exec /harness/zig-venv/bin/python -m ziglang cc -target aarch64-linux-gnu "$@"
EOF
  printf "#!/bin/sh\nexec /harness/zig-venv/bin/python -m ziglang ar \"\$@\"\n" >/harness/bin/zigar
  chmod +x /harness/bin/zigcc /harness/bin/zigar
  du -sh /harness/zig-venv' ;;

pm-nolinker) stage 03-pm-no-linker '
  D=/harness/s2-probes/pm
  [ -f $D/Cargo.toml ] || { cargo new -q $D && cd $D && printf "serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n" >>Cargo.toml && printf "#[derive(serde::Serialize)] struct S { a: u8 }\nfn main() { println!(\"{}\", serde_json::to_string(&S { a: 1 }).unwrap()); }\n" >src/main.rs; }
  cd $D && CARGO_TARGET_DIR=$D/target-nolinker cargo build' ;;

pm-zig) stage 04-pm-zig "cd /harness/s2-probes/pm && env $ZIGENV CARGO_TARGET_DIR=/harness/s2-probes/pm/target-zig cargo run -q" ;;

cdep) stage 05-cdep-zstd "
  D=/harness/s2-probes/cdep
  [ -f \$D/Cargo.toml ] || { cargo new -q \$D && cd \$D && echo 'zstd = \"0.13\"' >>Cargo.toml && printf 'fn main(){ let v=zstd::encode_all(&b\"hello hello hello\"[..],3).unwrap(); println!(\"{}\", v.len()); }\n' >src/main.rs; }
  cd \$D && env $ZIGENV cargo run -q" ;;

# Zero-env wiring hypothesis: rustup's defaults already follow HOME=/harness,
# cargo config carries the linker and the cc-rs vars, and symlinks in
# /harness/.local/bin (first on the recipe's PATH) expose the tools. No recipe
# env change, so no command-line bytes.
wire) stage 06-wire '
  set -e
  ZIG=$(ls /harness/zig-venv/lib/python3.*/site-packages/ziglang/zig)
  # Rewrite, never `sed -i`: on virtio-fs its replacement file lands 0600.
  head -n -1 /harness/bin/zigcc >/harness/bin/zigcc.new
  echo "exec $ZIG cc -target aarch64-linux-gnu \"\$@\"" >>/harness/bin/zigcc.new
  chmod 755 /harness/bin/zigcc.new && mv /harness/bin/zigcc.new /harness/bin/zigcc
  test -x /harness/bin/zigcc
  printf "#!/bin/sh\nexec %s ar \"\$@\"\n" "$ZIG" >/harness/bin/zigar
  cat /harness/bin/zigcc /harness/bin/zigar
  cat >/harness/.cargo/config.toml <<"EOF"
# The AVF guest has no C toolchain; zig (PyPI ziglang) links and compiles C.
[target.aarch64-unknown-linux-gnu]
linker = "/harness/bin/zigcc"

[env]
CC = "/harness/bin/zigcc"
AR = "/harness/bin/zigar"
EOF
  for t in cargo rustc rustup; do ln -sfn /harness/.cargo/bin/$t /harness/.local/bin/$t; done
  ls -l /harness/.local/bin' ;;

wire-check) stage 07-wire-check '
  set -e
  unset RUSTUP_HOME CARGO_HOME
  export PATH=/harness/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
  command -v cargo; cargo -V; rustc -V
  cd /harness/s2-probes/pm && CARGO_TARGET_DIR=/harness/s2-probes/pm/target-wire2 cargo run -q
  cd /harness/s2-probes/cdep && CARGO_TARGET_DIR=/harness/s2-probes/cdep/target-wire2 cargo run -q' ;;

run-noexec) stage 08-run-tmpfs-target 'cd /harness/s2-probes/pm && CARGO_TARGET_DIR=/run/s2-pm-target2 cargo build -q' ;;

pt-fetch) stage 09-pt-fetch 'cd /workspace/panoptest && cargo fetch --locked' ;;
pt-rel-j8-r2) stage 10-pt-release-j8 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-rel-j8-r2 cargo build --locked --release -j 8 && /harness/s2-probes/pt-rel-j8-r2/release/panoptest --version' ;;
pt-rel-j4) stage 11-pt-release-j4 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-rel-j4-r2 cargo build --locked --release -j 4' ;;
pt-test-build) stage 12-pt-test-build 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-test-r2 cargo build --locked --tests -j 8' ;;
pt-install) stage 13-pt-install 'set -e; mkdir -p /harness/bin && cp /harness/s2-probes/pt-rel-j8-r2/release/panoptest /harness/.cargo/bin/panoptest && ln -sfn /harness/.cargo/bin/panoptest /harness/.local/bin/panoptest && panoptest --version' ;;
nextest) stage 14-install-nextest 'cargo install --locked cargo-nextest@0.9.137 && cargo nextest --version' ;;
mutants) stage 15-install-mutants 'cargo install --locked cargo-mutants@27.1.0 && cargo mutants --version' ;;
du) stage 16-du 'du -sh /harness/.rustup /harness/.cargo /harness/zig-venv /harness/s2-probes/* /workspace/panoptest/target /harness/.cache/* 2>/dev/null; df -h /harness /run' ;;

pt-self-tests) stage 17-pt-self-tests 'cd /workspace/panoptest && panoptest run self-tests --json > /workspace/.hermes-daily/s2-out/17-self-tests.json; rc=$?; panoptest show --help >/dev/null 2>&1; echo "panoptest exit=$rc"; exit $rc' ;;
pt-self-e2e) stage 18-pt-self-e2e 'cd /workspace/panoptest && panoptest run self-e2e --json > /workspace/.hermes-daily/s2-out/18-self-e2e.json; rc=$?; echo "panoptest exit=$rc"; exit $rc' ;;
pt-gate) stage 19-pt-gate-verify 'cd /workspace/panoptest && panoptest check verify --json > /workspace/.hermes-daily/s2-out/19-gate-verify.json; rc=$?; echo "panoptest exit=$rc"; exit $rc' ;;

nff) stage 20-nextest-no-fail-fast 'cd /workspace/panoptest && cargo nextest run --locked --no-fail-fast 2>&1 | grep -E "^ *(FAIL|Summary)|^error" ' ;;
pt-warm) stage 21-pt-self-tests-warm 'cd /workspace/panoptest && panoptest run self-tests --json > /workspace/.hermes-daily/s2-out/21-self-tests-warm.json; echo "exit=$?"; true' ;;
par4) stage 22-par-4xj2 'cd /workspace/panoptest && for i in 1 2 3 4; do CARGO_TARGET_DIR=/harness/s2-probes/par4-$i cargo build --locked --release -q -j 2 & done; wait' ;;
par8) stage 23-par-8xj1 'cd /workspace/panoptest && for i in 1 2 3 4 5 6 7 8; do CARGO_TARGET_DIR=/harness/s2-probes/par8-$i cargo build --locked --release -q -j 1 & done; wait' ;;
par8j2) stage 24-par-8xj2 'cd /workspace/panoptest && for i in 1 2 3 4 5 6 7 8; do CARGO_TARGET_DIR=/harness/s2-probes/par8j2-$i cargo build --locked --release -q -j 2 & done; wait; free -m' ;;

wrap-o1) stage 25-wrapper-drop-O1 '
  set -e
  sed "s/^    -Wl,--fix-cortex-a53-843419|--target=\*) ;;/    -Wl,--fix-cortex-a53-843419|-Wl,-O1|--target=*) ;;/" /harness/bin/zigcc >/harness/bin/zigcc.new
  chmod 755 /harness/bin/zigcc.new && mv /harness/bin/zigcc.new /harness/bin/zigcc
  grep -n O1 /harness/bin/zigcc
  cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-rel-o1 cargo build --locked --release -j 8 2>&1 | grep -c "linker optimization" || true
  cp /harness/s2-probes/pt-rel-o1/release/panoptest /harness/.cargo/bin/panoptest && panoptest --version' ;;
mcp-test) stage 26-mcp-test 'cd /workspace && hermes mcp list 2>&1 | tail -20; hermes mcp test panoptest 2>&1 | tail -30' ;;
mcp-run) stage 27-mcp-run 'cd /workspace && hermes -z "$(cat /workspace/.hermes-daily/prompt-mcp-run.txt)" --yolo 2>&1 | tail -60' ;;

target-glob) stage 28-target-glob 'cd /workspace && hermes -z "$(cat /workspace/.hermes-daily/prompt-target-glob.txt)" --yolo 2>&1 | tail -60' ;;

target-glob-2) stage 29-target-glob-2 'cd /workspace && hermes -z "$(cat /workspace/.hermes-daily/prompt-target-glob-2.txt)" --yolo 2>&1 | tail -60' ;;

probe16) stage 30-probe-16 'nproc; head -2 /proc/meminfo' ;;
rel-j16) stage 31-pt-release-j16 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-rel-j16 cargo build --locked --release -q -j 16' ;;
rel-j8-16) stage 32-pt-release-j8-on16 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-rel-j8-on16 cargo build --locked --release -q -j 8' ;;
par2j8) stage 33-par-2xj8 'cd /workspace/panoptest
  (while :; do awk "/MemAvailable/ {print \$2}" /proc/meminfo; sleep 1; done) >/workspace/.hermes-daily/s2-out/33-memavail.txt & S=$!
  P=; for i in 1 2; do CARGO_TARGET_DIR=/harness/s2-probes/par2j8-$i cargo build --locked --release -q -j 8 & P="$P $!"; done; wait $P; kill $S
  sort -n /workspace/.hermes-daily/s2-out/33-memavail.txt | head -1' ;;
par4j4) stage 34-par-4xj4 'cd /workspace/panoptest && for i in 1 2 3 4; do CARGO_TARGET_DIR=/harness/s2-probes/par4j4-$i cargo build --locked --release -q -j 4 & done; wait' ;;
test-on16) stage 35-pt-test-build-on16 'cd /workspace/panoptest && CARGO_TARGET_DIR=/harness/s2-probes/pt-test-on16 cargo build --locked --tests -q -j 16' ;;

tmpfs-mount) stage 36-tmpfs-mount 'set -e; mkdir -p /run/s2t && mount -t tmpfs -o size=12g,exec,mode=755 s2t /run/s2t && mount | grep s2t && df -h /run/s2t' ;;
tmp-j8) stage 37-tmpfs-1xj8 'cd /workspace/panoptest && CARGO_TARGET_DIR=/run/s2t/rel-j8 cargo build --locked --release -q -j 8 && /run/s2t/rel-j8/release/panoptest --version' ;;
tmp-2j8) stage 38-tmpfs-2xj8 'cd /workspace/panoptest && for i in 1 2; do CARGO_TARGET_DIR=/run/s2t/par2j8-$i cargo build --locked --release -q -j 8 & done; wait; ls /run/s2t/par2j8-*/release/panoptest | wc -l' ;;
tmp-4j4) stage 39-tmpfs-4xj4 'cd /workspace/panoptest && for i in 1 2 3 4; do CARGO_TARGET_DIR=/run/s2t/par4j4-$i cargo build --locked --release -q -j 4 & done; wait; ls /run/s2t/par4j4-*/release/panoptest | wc -l; df -h /run/s2t' ;;
vfs-2j8) stage 40-virtiofs-2xj8-again 'cd /workspace/panoptest && for i in 1 2; do CARGO_TARGET_DIR=/harness/s2-probes2/par2j8-$i cargo build --locked --release -q -j 8 & done; wait; ls /harness/s2-probes2/par2j8-*/release/panoptest | wc -l' ;;

*) echo "unknown stage: $1" >&2; exit 2 ;;
esac
