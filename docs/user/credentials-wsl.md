# WSL setup for the credential broker

> Status: documentation-only as of Phase 3 (workspace 0.0.2).
> The instructions below are the design we plan to validate in
> milestone 3.12 on a real Windows + WSL machine. They have not
> yet been walked end-to-end on hardware. If you go through them
> and something is wrong, please file an issue (or a PR) so the
> doc tracks reality.

The Solenoid daemon's credential broker uses
[D-Bus Secret Service](https://specifications.freedesktop.org/secret-service/latest/)
to store secrets on Linux. Inside WSL, that means you need a
Secret Service implementation running and reachable on the
session bus before the daemon's startup probe (`Broker::doctor`)
will pass. The two common implementations are
[**GNOME Keyring**](https://wiki.gnome.org/Projects/GnomeKeyring)
and [**KeePassXC**](https://keepassxc.org/) (with its Secret
Service integration enabled).

This guide walks both setups. Pick whichever fits your existing
WSL environment.

## Prerequisites

- WSL2 (WSL1 doesn't carry a session D-Bus reliably; this guide
  assumes WSL2).
- A Linux distribution inside WSL — Ubuntu 22.04+ or Debian 12+
  are the assumed defaults. Adapt package names for other
  distros.
- A working session D-Bus inside WSL. Recent Ubuntu/Debian
  images set this up automatically when you install
  `dbus-user-session`. To check:

  ```bash
  systemctl --user status dbus
  ```

  If `systemctl --user` is not available (some minimal images
  ship without systemd-user), you'll need to launch D-Bus
  manually before each daemon run:

  ```bash
  eval "$(dbus-launch --sh-syntax)"
  ```

- The build prerequisites for the Solenoid workspace:
  ```bash
  sudo apt install -y libdbus-1-dev libsecret-1-dev pkg-config protobuf-compiler
  ```

## Path A: GNOME Keyring (recommended for headless WSL)

GNOME Keyring is the more lightweight option for WSL: no GUI, no
KeePassXC database to maintain, just a daemon that exposes Secret
Service over D-Bus. It does require you to enter a master password
to unlock the keyring on first use per session.

Install:

```bash
sudo apt install -y gnome-keyring libpam-gnome-keyring
```

Start the keyring components and unlock the keyring (the
`--unlock` flag reads the password from stdin):

```bash
echo -n "your-keyring-password" | gnome-keyring-daemon --unlock --components=secrets
```

For an interactive daemon launch (useful for the first run, lets
you confirm everything works):

```bash
gnome-keyring-daemon --start --components=secrets,pkcs11,ssh
```

Confirm the Secret Service name is now on the session bus:

```bash
dbus-send --session --print-reply --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
    string:org.freedesktop.secrets
```

The reply should include `boolean true`.

Verify the Solenoid backend probe passes:

```bash
cargo run -p solenoid-doctor -- probe --service solenoid-test
```

You should see:

```
OK: keyring backend round-trip succeeded under service `solenoid-test` ...
```

The probe writes a fresh UUID-suffixed entry, reads it back, and
deletes it before exiting — no permanent state is left behind.

### Persisting across `wsl --shutdown`

`wsl --shutdown` terminates all WSL processes, including
`gnome-keyring-daemon`. The keyring DB persists on disk under
`~/.local/share/keyrings/`, but you'll need to re-unlock it on
the next session.

The simplest pattern is to source the unlock command in your
shell rc:

```bash
# In ~/.bashrc or ~/.zshrc
if ! pgrep -u "$USER" gnome-keyring-daemon >/dev/null 2>&1; then
    eval "$(gnome-keyring-daemon --start --components=secrets)"
    export GNOME_KEYRING_CONTROL GNOME_KEYRING_PID GPG_AGENT_INFO SSH_AUTH_SOCK
fi
```

This launches the daemon if it's not already running, exporting
the env vars subsequent `cargo run` invocations need to find it.
The first command that touches the keyring will prompt for the
master password (the keyring crate's macOS-style behavior).

## Path B: KeePassXC (recommended if you already use KeePassXC)

If you already keep your secrets in a KeePassXC database, you
can expose that database to the Solenoid broker by enabling
KeePassXC's built-in Secret Service integration.

Install KeePassXC inside WSL — note that this assumes you have
an X server / Wayland forwarding configured for WSL (WSLg on
Windows 11 includes this; for older Windows you'll need an X
server on the host):

```bash
sudo apt install -y keepassxc
```

In KeePassXC: **Tools → Settings → Secret Service Integration**.

- Check **"Enable KeePassXC Freedesktop.org Secret Service
  integration"**.
- Under **"Exposed database groups"**, add the group(s) you want
  Solenoid to be able to read. The Solenoid broker only ever
  writes under the `"solenoid"` service name, so a group called
  `Solenoid` is conventional but not required.

Open your KeePassXC database (the broker can't read locked
databases). Confirm Secret Service is on the bus:

```bash
dbus-send --session --print-reply --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
    string:org.freedesktop.secrets
```

Verify the Solenoid backend probe:

```bash
cargo run -p solenoid-doctor -- probe --service solenoid-test
```

### Caveats for the KeePassXC path

- The broker writes go into the database group you exposed in
  KeePassXC settings. KeePassXC will prompt you to confirm each
  write the first time (this is the GUI integration's
  acknowledgement step; it doesn't affect the wire protocol).
- If you close KeePassXC, Secret Service goes away with it. The
  daemon's startup doctor probe will then fail. KeePassXC must
  be running with the database unlocked for the daemon to start.
- KeePassXC's Secret Service integration was historically
  GUI-prompt-heavy. Recent versions (2.7+) have a "Don't ask
  again for this database" option per requesting application;
  enable that for the daemon path or you'll see prompts on every
  read.

## Troubleshooting

**`solenoid-doctor probe` reports
`backend unavailable`.** No Secret Service implementation is
running, or it's not reachable on the session bus. Check
`dbus-send --print-reply ... string:org.freedesktop.secrets`
returns `boolean true`. If GNOME Keyring is running but the
probe still fails, confirm `XDG_RUNTIME_DIR` is set and points
at `/run/user/$UID`.

**`solenoid-doctor probe` reports `permission denied`.** The
keyring is locked. For GNOME Keyring, unlock it with the
`gnome-keyring-daemon --unlock` invocation above. For KeePassXC,
unlock the database in the GUI.

**Daemon refuses to start with
`backend doctor probe failed`.** Same root causes as the doctor
CLI. As a last-resort escape hatch — useful in headless CI lanes
where Secret Service is genuinely unavailable — set
`SOLENOID_SKIP_BACKEND_DOCTOR=1` in the environment. The daemon
will skip the probe and start, but any `cred enroll` /
`cred rotate` call will fail at the backend layer. This flag is
not a fix; it's a way to get the daemon up so you can inspect
state.

**On `wsl --shutdown`, my keyring entries are lost.** Only
GNOME Keyring's encrypted database (under
`~/.local/share/keyrings/`) persists across shutdowns; the
running daemon does not. Re-unlock the keyring after each
`wsl --shutdown` (the rc-script pattern above automates this).
KeePassXC databases persist trivially — they're regular files.

**The probe passes from `solenoid-doctor` but the daemon's
startup probe fails.** Most likely the daemon is being launched
under a different `XDG_RUNTIME_DIR` / D-Bus session than your
shell. If you're launching the daemon from systemd, the user
session bus must be available — `systemctl --user start
dbus` may need to run before the daemon service.

## What the broker writes

Service name: `"solenoid"` for production daemon entries,
`"solenoid-test"` for the `#[ignore]`-gated test suite. Account
name format: `"cred-{credential_id}"` where `credential_id` is a
UUID v4. Each enrolled credential corresponds to one entry under
this service/account pair.

To inspect what Solenoid has written:

```bash
secret-tool search service solenoid
```

To clean up `"solenoid-test"` cruft (after running the
`#[ignore]`-gated tests):

```bash
cargo run -p solenoid-doctor -- clean-test
```

This wipes the four documented smoke-test accounts under
`"solenoid-test"`. It never touches `"solenoid"` entries.
