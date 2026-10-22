set -u
B=$HOME/.local/share/proxenos/bin
systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null
cat ~/.local/share/proxenos/config.toml 2>/dev/null || echo "(no config.toml)"
systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 "$B/proxd"
sleep 8
systemctl --user is-active proxd-rr0278
P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "MainPID=$P exe=$(readlink /proc/$P/exe)"
echo "label(apparmor/current)=$(cat /proc/$P/attr/apparmor/current 2>&1) label(current)=$(cat /proc/$P/attr/current 2>&1)"
journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-20s" | sed "s/\x1b\[[0-9;]*m//g" | grep -iE "container tier|posture|firecracker|micro-vm|virtualized|WARN|ERROR|listening|socket" | head -30
