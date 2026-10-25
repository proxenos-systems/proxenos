set -eu
export DEBIAN_FRONTEND=noninteractive
sudo -n apt-get update -q
sudo -n apt-get install -y -q build-essential pkg-config protobuf-compiler libseccomp-dev libdbus-1-dev docker.io zstd dbus-user-session git curl uidmap
sudo -n usermod -aG kvm,docker proxenos
if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
fi
"$HOME/.cargo/bin/rustup" --version
protoc --version; docker --version; dpkg -l libseccomp2 | tail -1
echo TOOLCHAIN-DONE
