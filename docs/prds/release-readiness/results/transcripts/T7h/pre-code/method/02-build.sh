set -eu
cd ~/rr0278/src
cat > ~/rr0278/build.sh <<'IN'
set -eu
. ~/.cargo/env
cd ~/rr0278/src
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=$HOME/rr0278/guest/proxenos-firecracker-guest.tar.zst
date -u +%FT%TZ
time cargo build -p proxenos-daemon -p proxenos-doctor -p proxenos-test-client
echo BUILD-EXIT=$?
date -u +%FT%TZ
IN
nohup setsid bash ~/rr0278/build.sh > ~/rr0278/build.log 2>&1 < /dev/null &
echo started pid $!
