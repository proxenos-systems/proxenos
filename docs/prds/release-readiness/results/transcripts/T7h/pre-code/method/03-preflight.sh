set -u
echo "## preflight $(date -u +%FT%TZ)"
uname -r; grep PRETTY /etc/os-release
sysctl kernel.apparmor_restrict_unprivileged_userns kernel.apparmor_restrict_unprivileged_unconfined kernel.unprivileged_userns_clone user.max_user_namespaces 2>&1
ls -l /dev/kvm; id
sudo -n loginctl enable-linger proxenos
systemctl --user is-system-running 2>&1; echo "DBUS=${DBUS_SESSION_BUS_ADDRESS:-unset} XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-unset}"
B=$HOME/.local/share/proxenos/bin
mkdir -p "$B"
install -m 0755 ~/rr0278/src/target/debug/proxd "$B/proxd.tmp" && mv "$B/proxd.tmp" "$B/proxd"
install -m 0755 ~/rr0278/vmm/firecracker "$B/firecracker"
sha256sum "$B/proxd" "$B/firecracker"
~/rr0278/src/target/debug/proxenos-doctor sandbox; echo "doctor-exit=$?"
~/rr0278/src/target/debug/proxenos-doctor --help 2>&1 | sed -n '/Commands/,/Options/p'
