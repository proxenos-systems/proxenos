section: Added

- **Linux: an AppArmor profile lets container sandboxes run on Ubuntu 24.04+.** The AppImage writes
  one for your proxd to `~/.local/share/proxenos/apparmor/proxd`; load it once with the `sudo`
  commands a failed container create prints (with the container tier on, proxd's startup line
  names them too), then restart proxd. It lifts Ubuntu's unprivileged-user-namespace restriction
  for proxd and the programs it starts (and for anything running as you that replaces that
  binary), unlike setting the sysctl to 0. The default virtualized tier never needed it.
