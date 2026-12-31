# WSL setup for the credential broker

The Proxenos daemon's credential broker uses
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

- The build prerequisites for the Proxenos workspace (matches
  `README.md` "Building from source"):
  ```bash
  sudo apt install -y protobuf-compiler libdbus-1-dev pkg-config
  ```
  The workspace's `keyring` crate is configured with the
  `sync-secret-service` feature, which talks to D-Bus through the
  system's `libdbus` and does **not** link `libsecret`. `libsecret-1-dev` is
  not required.

- For inspection / troubleshooting (`secret-tool` referenced
  below), install `libsecret-tools`:
  ```bash
  sudo apt install -y libsecret-tools
  ```

## Path A: GNOME Keyring (recommended for headless WSL)

GNOME Keyring is the more lightweight option for WSL: no GUI, no
KeePassXC database to maintain, just a daemon that exposes Secret
Service over D-Bus. It requires a master password to unlock the
keyring; on first use the password is set, and on subsequent
sessions the same password unlocks the existing keyring.

Install:

```bash
sudo apt install -y gnome-keyring libpam-gnome-keyring
```

**First-run setup.** Two invocations are needed in sequence — the
first creates `~/.local/share/keyrings/login.keyring` on disk with
the chosen master password, and the second starts the daemon so it
registers that file as the `login` collection on the session bus.
Running only one is not enough.

```bash
# 1. Set the master password and create the on-disk keyring file.
echo -n "your-keyring-password" | gnome-keyring-daemon --unlock --components=secrets

# 2. Start the daemon and register the secrets / pkcs11 / ssh
#    components. This is what surfaces the `login` collection on
#    the session bus.
gnome-keyring-daemon --start --components=secrets,pkcs11,ssh
```

Without step 2, the on-disk file exists but no `login` collection
is registered, and `proxenos-doctor probe` fails with `Object does
not exist at path "/org/freedesktop/secrets/collection/login"`.

If `dbus-user-session` is configured (true on Ubuntu 24.04), an
empty `gnome-keyring-daemon` may already be running via D-Bus
auto-activation when something first asks for
`org.freedesktop.secrets`; that auto-spawn does not unlock the
login keyring. The two-step recipe above replaces it.

Confirm the Secret Service name is now on the session bus:

```bash
dbus-send --session --print-reply --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
    string:org.freedesktop.secrets
```

The reply should include `boolean true`.

Verify the Proxenos backend probe passes:

```bash
cargo run -p proxenos-doctor -- probe --service proxenos-test
```

You should see:

```
OK: keyring backend round-trip succeeded under service `proxenos-test` ...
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
if ! pgrep -u "$USER" -f gnome-keyring-daemon >/dev/null 2>&1; then
    echo -n "your-keyring-password" | gnome-keyring-daemon --unlock --components=secrets >/dev/null
    eval "$(gnome-keyring-daemon --start --components=secrets,pkcs11,ssh)"
    export GNOME_KEYRING_CONTROL GNOME_KEYRING_PID SSH_AUTH_SOCK
fi
```

The `pgrep -f` form is necessary: the kernel truncates `/proc/.../comm`
to 15 characters, so `gnome-keyring-daemon` (20 characters) never
matches a non-`-f` `pgrep`. Without `-f`, the script always falls
into the "not running" branch and respawns the daemon.

The two-step launch (unlock + start) mirrors the first-run recipe
above. If you embed the master password in your rc file, treat the
file as sensitive — anyone who can read it can unlock the keyring.
Alternatives: read the password from a file under `~/.config/`
with mode `0600`, or prompt interactively with `read -s` on
shell startup.

## Path B: KeePassXC (recommended if you already use KeePassXC)

If you already keep your secrets in a KeePassXC database, you
can expose that database to the Proxenos broker by enabling
KeePassXC's built-in Secret Service integration.

Install KeePassXC inside WSL — note that this assumes you have
an X server / Wayland forwarding configured for WSL (WSLg on
Windows 11 includes this; for older Windows you'll need an X
server on the host):

```bash
sudo apt install -y keepassxc
```

KeePassXC's Secret Service integration has **two layers** of
configuration; both need to be set.

**Application-wide toggle** — **Tools → Settings → Secret Service
Integration** (or edit `~/.config/keepassxc/keepassxc.ini`
directly):

- Enable **"KeePassXC Freedesktop.org Secret Service
  integration"**.
- Optional: uncheck "Confirm before access" if you don't want
  a GUI dialog on every Proxenos read; otherwise the daemon's
  background reads will block on the prompt.

```ini
[FdoSecrets]
Enabled=true
ConfirmAccessItem=false
```

**Per-database settings** — **Database → Database Settings →
Secret Service Integration** (with the database open and
unlocked):

- Tick **"Expose entries under this database to Secret Service"**.
- Pick a group to expose (e.g. a top-level group named
  `Proxenos`). The Proxenos broker writes under the `"proxenos"`
  account-key prefix regardless of the group's name.

Per-database settings are stored inside the `.kdbx` file itself
and travel with the database. The application-wide toggle is
machine-local.

The collection KeePassXC exposes is named after the database
filename (URL-encoded), not `login` — e.g. opening
`mydb.kdbx` exposes a collection at
`/org/freedesktop/secrets/collection/mydb`. The keyring crate
resolves via the `default` alias, so this is transparent to the
broker.

Open your KeePassXC database (the broker can't read locked
databases). Confirm Secret Service is on the bus:

```bash
dbus-send --session --print-reply --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
    string:org.freedesktop.secrets
```

Verify the Proxenos backend probe:

```bash
cargo run -p proxenos-doctor -- probe --service proxenos-test
```

### Caveats for the KeePassXC path

- **`gnome-keyring` and `keepassxc` compete for the same D-Bus
  name.** On Ubuntu 24.04 with `dbus-user-session` configured,
  if both packages are installed, systemd-user prefers
  `gnome-keyring-daemon` for `org.freedesktop.secrets`
  auto-activation. To use KeePassXC as the primary, either
  uninstall `gnome-keyring`, or kill its daemon
  (`pkill -f gnome-keyring`) before launching KeePassXC, or
  mask the auto-activation
  (`systemctl --user mask org.freedesktop.secrets.service`,
  one-time).

- **Binary-safety limitation.** KeePassXC's FdoSecrets
  implementation stores values through Qt's `QString` storage,
  which reinterprets non-ASCII bytes as invalid UTF-8 and
  replaces them with U+FFFD (`0xEF 0xBF 0xBD`). ASCII content
  (`api_key`, `oauth_token`, base64-wrapped data) round-trips
  fine; raw binary blobs (e.g. X.509 DER, raw key bytes) get
  corrupted. Proxenos's `binary_round_trip_handles_non_utf8_bytes`
  smoke test detects this and skips its full-range assertion
  with a notice. Same caveat as KDE's `secretservicecompat` shim
  documented in `docs/architecture/credentials.md`.

- **Confirmation prompts.** With `ConfirmAccessItem=true` (the
  default), KeePassXC pops a GUI dialog on every Secret Service
  read. The daemon's startup doctor probe and reconciliation
  pass would each trigger one. Set `ConfirmAccessItem=false` for
  unattended daemon use.

- **If you close KeePassXC, Secret Service goes away with it.**
  The daemon's startup doctor probe will then fail. KeePassXC
  must be running with the database unlocked for the daemon to
  start.

- **First-run with both providers.** If `gnome-keyring` is
  installed and got auto-activated by systemd before you launched
  KeePassXC, KeePassXC may not be able to claim the bus name. Kill
  any running `gnome-keyring-daemon` first.

## Troubleshooting

**`proxenos-doctor probe` reports
`backend unavailable`.** No Secret Service implementation is
running, or it's not reachable on the session bus. Check
`dbus-send --print-reply ... string:org.freedesktop.secrets`
returns `boolean true`. If GNOME Keyring is running but the
probe still fails, confirm `XDG_RUNTIME_DIR` is set and points
at `/run/user/$UID`. The probe also says this if the keyring is
locked and its password prompt is closed or cannot be shown. For
GNOME Keyring, unlock it with the `gnome-keyring-daemon --unlock`
invocation above. For KeePassXC, unlock the database in the GUI.

**`proxenos-doctor probe` reports `backend refused write`, or the
daemon `backend doctor put failed` with `permission denied`.** The
Secret Service has no default collection. For GNOME Keyring, run
both commands of the Path A first-run recipe. For KeePassXC, open a
database and expose it, as in Path B.

**The daemon reports `backend doctor get failed` with
`permission denied`.** The test entry was written and could not be
read back. With KeePassXC, that is what a denied access dialog leads
to: allow it, or see "Confirmation prompts" above.

**`proxenos-doctor probe` reports
`Object does not exist at path "/org/freedesktop/secrets/collection/login"`.**
A Secret Service implementation is on the bus but no `login`
collection has been registered. The most common cause on a fresh
WSL is running only `gnome-keyring-daemon --unlock` without the
follow-up `--start --components=secrets,pkcs11,ssh`. Run both, in
order, per the Path A first-run recipe.

**Daemon refuses to start with
`backend doctor probe failed`.** Same root causes as the doctor
CLI. As a last-resort escape hatch — useful in headless CI lanes
where Secret Service is genuinely unavailable — set
`PROXENOS_SKIP_BACKEND_DOCTOR=1` in the environment. The daemon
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

**The probe passes from `proxenos-doctor` but the daemon's
startup probe fails.** Most likely the daemon is being launched
under a different `XDG_RUNTIME_DIR` / D-Bus session than your
shell. If you're launching the daemon from systemd, the user
session bus must be available — `systemctl --user start
dbus` may need to run before the daemon service.

## What the broker writes

Service name: `"proxenos"` for production daemon entries,
`"proxenos-test"` for the `#[ignore]`-gated test suite. Account
name format: `"cred-{credential_id}"` where `credential_id` is a
UUID v4. Each enrolled credential corresponds to one entry under
this service/account pair.

To inspect what Proxenos has written:

```bash
secret-tool search service proxenos
```

To clean up `"proxenos-test"` cruft (after running the
`#[ignore]`-gated tests):

```bash
cargo run -p proxenos-doctor -- clean-test
```

This wipes the four documented smoke-test accounts under
`"proxenos-test"`. It never touches `"proxenos"` entries.
