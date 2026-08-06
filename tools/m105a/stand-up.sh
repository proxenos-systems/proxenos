#!/bin/bash
# byzantion/10.5a pane-observation stand-up — DISPOSABLE (rm -rf ~/proxenos-m105a).
#
# The cast, all on loopback:
#   entitlementd  127.0.0.1:8650  — the REAL voucher service, hermetic-local
#                                   (fixture issuer; the fixture root comp'd)
#   agora         127.0.0.1:3340  — hosted (entitlement-gated) relay,
#                                   plain-HTTP LAN de-risk posture
#   seat A                        — voucherless AT START; fetches from
#                                   entitlementd, REBINDS, gets admitted —
#                                   the full activation loop, live
#   seat B                        — voucherless FOREVER (its entitlement URL
#                                   is a dead port): renders the subscribe
#                                   banner in the Fleet pane
#
# Both seats sit in the BOOTSTRAP window (no snapshot.bin) on purpose: a
# plain-HTTP relay can never enter a signed ceiling, and epoch 0 is the
# activation moment the bootstrap relay list exists for.
set -euo pipefail

ROOT="$HOME/proxenos-m105a"
REPO="$HOME/workspace/proxenos"
BIN="$REPO/target/debug"
EE_BIN="$REPO/ee/target/debug"
SPIKE_BIN="$REPO/spikes/iroh-mesh/target/debug"
FIX="$ROOT/fixtures"
RUN="$ROOT/run"

mkdir -p "$FIX" "$RUN" "$ROOT/seat-a/mesh" "$ROOT/seat-a/tmp" \
         "$ROOT/seat-b/mesh" "$ROOT/seat-b/tmp"

# ── 1. The fixture mesh: root + two seat identities + agora's coordinator key.
if [ ! -f "$FIX/root-pub.sec1" ]; then
  "$SPIKE_BIN/mesh-root" provision --out "$FIX" \
    --device seat-a --device seat-b --device agora-coord
fi

# ── 2. The fixture issuer + the entitlement DB: the fixture root, comped open-ended.
if [ ! -f "$FIX/issuer.key" ]; then
  "$EE_BIN/proxenos-entitlementd" keygen \
    --out "$FIX/issuer.key" --pub-out "$FIX/issuer.pub.sec1"
fi
ROOT_HASH=$(shasum -a 256 "$FIX/root-pub.sec1" | awk '{print $1}')
"$EE_BIN/proxenos-entitlementd" comp --db "$RUN/ent.db" add "$ROOT_HASH" --until never || true

# ── 3. Keys into place (0600 — proxd and agora both refuse group/other bits).
for seat in a b; do
  cp "$FIX/seat-$seat.secret" "$ROOT/seat-$seat/mesh/transport.key"
  cp "$FIX/root-pub.sec1"     "$ROOT/seat-$seat/mesh/root-pub.sec1"
  chmod 600 "$ROOT/seat-$seat/mesh/transport.key"
done
cp "$FIX/agora-coord.secret" "$RUN/agora.transport.key"
chmod 600 "$RUN/agora.transport.key"

# ── 4. Configs.
cat > "$RUN/agora.toml" <<EOF
root_pub        = "$FIX/root-pub.sec1"
boot_snapshot   = "$FIX/snapshot-1.bin"
verifier_policy = "allow-dev-software"
events_jsonl    = "$RUN/agora-events.jsonl"

[relay]
http_bind = "127.0.0.1:3340"

[relay.entitlement]
issuer_pubs = ["$FIX/issuer.pub.sec1"]

[coordinator]
transport_key = "$RUN/agora.transport.key"
# The relay's own URL — the fsn1 config shape, so the rig exercises the H2
# self-admission (the coordinator dials its own gated relay voucher-less)
# rather than skipping the self-dial entirely (byzantion/10.6b).
relay_urls = ["http://127.0.0.1:3340"]
lan_discovery = false
EOF

seat_config() { # $1 = seat dir, $2 = entitlement url
  cat > "$1/config.toml" <<EOF
[mesh]
relay_urls = ["http://127.0.0.1:3340"]
verifier_policy = "allow-dev-software"

[mesh.entitlement]
url = "$2"
managed_suffixes = ["127.0.0.1"]
refresh_secs = 60
EOF
}
seat_config "$ROOT/seat-a" "http://127.0.0.1:8650"
# Seat B's service URL is a dead port: fetch fails TRANSPORT (hourly quiet
# retry), the seat stays voucherless, and the relay's typed deny is what
# the Fleet pane must render.
seat_config "$ROOT/seat-b" "http://127.0.0.1:9"

# ── 5. Boot, in dependency order. Logs under run/.
echo "== entitlementd (127.0.0.1:8650)"
"$EE_BIN/proxenos-entitlementd" serve --db "$RUN/ent.db" \
  --issuer-key-file "$FIX/issuer.key" --listen 127.0.0.1:8650 \
  > "$RUN/entitlementd.log" 2>&1 &
echo $! > "$RUN/entitlementd.pid"

echo "== agora (relay 127.0.0.1:3340, hosted)"
"$BIN/proxenos-agora" --config "$RUN/agora.toml" \
  > "$RUN/agora.log" 2>&1 &
echo $! > "$RUN/agora.pid"
sleep 2

# Each seat gets a PRIVATE TMPDIR so the daemons cannot collide on (or
# hijack) the default per-uid socket — the selfhost daemon's included.
echo "== seat A (activates live: fetch -> rebind -> admitted)"
TMPDIR="$ROOT/seat-a/tmp" RUST_LOG=info,mesh=debug \
  "$BIN/proxd" --state-dir "$ROOT/seat-a" \
  > "$RUN/seat-a.log" 2>&1 &
echo $! > "$RUN/seat-a.pid"

echo "== seat B (stays voucherless: the banner's seat)"
TMPDIR="$ROOT/seat-b/tmp" RUST_LOG=info,mesh=debug \
  "$BIN/proxd" --state-dir "$ROOT/seat-b" \
  > "$RUN/seat-b.log" 2>&1 &
echo $! > "$RUN/seat-b.pid"

echo
echo "Stack is up. Tear down with: $ROOT/tear-down.sh"
