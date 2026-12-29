<!-- Released apps show this file's address in Settings, for good (app/src/lib/panes/SettingsPane.svelte).
     Never move, rename or delete it. app/tests/updateGuide.test.ts pins both. -->

# Updating Proxenos

The app can update itself: open **Settings**, find **Software updates** and press **Check for
updates**. If it finds a newer version, press **Install**. The app then starts again as the new one.

If the check finds none, or fails, look for yourself.

## Is there a newer version?

1. **Yours:** in Settings, under **Software updates**, after the word "Proxenos".
2. **The newest:** on https://github.com/proxenos-systems/proxenos/releases, the one marked
   "Latest". Its name is the version with a "v" before it.

If the newest one has a higher number than yours, update by hand. If both are the same, there is
nothing to install. The app may still say that your version is more than 90 days old: it goes only by
the date of your version and your computer's clock, and it blocks nothing. We mean to publish a new
version at least every 60 days. If the newest one is older than 90 days, ask us:
https://github.com/proxenos-systems/proxenos/issues

## Update by hand on a Mac

1. On the releases page, open the newest version and download `Proxenos.dmg`.
2. Quit the Proxenos app.
3. Open `Proxenos.dmg` and drag Proxenos onto the Applications folder in the same window. Replace the
   old one when the Finder asks.
4. Open Proxenos from your Applications folder, not from the disk image. macOS checks a downloaded app
   when you first open it. If it says that it cannot check the app, or that the app is damaged, do not
   go on: move the app to the Trash and download it again from the releases page.
5. Go on with "The daemon" below.

## Update by hand on Linux

1. On the releases page, open the newest version and download the file that ends in `.AppImage`, not
   the one that ends in `.AppImage.tar.gz`. Take it only from that page: Linux does not check it for
   you. If the release's text says how to check where the file comes from, do that before you start it.
2. Quit the Proxenos app.
3. Allow the new file to run: `chmod +x Proxenos_<version>_amd64.AppImage`.
4. Start it. When it works, delete the old file. If a menu entry starts the old file, change it.
5. Go on with "The daemon" below.

## The daemon

Proxenos has a part that runs in the background, the daemon (`proxd`). An update of the app does not
replace the daemon that is running.

1. In the app, connect to the daemon.
2. Open Settings. If the daemon is older than the app, **Refresh daemon** is under **Launch at login**.
3. Press it when no sandbox is doing work that you need: **it ends all running sandboxes**.

On a Mac with "Start the daemon at login" on, the new daemon also starts by itself the next time you
log in. On Linux it does not: there, only **Refresh daemon** replaces it.

If the app does not offer it, but **About** at the bottom of Settings shows an older daemon version, the
app does not manage that daemon. Update it the way you installed it, and start it again.

## What stays

An update keeps the daemon's settings and data, with this machine's own keys. They are not inside the
app, but in this folder. Do not delete it.

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/proxenos` |
| Linux | `~/.local/share/proxenos`, or `proxenos` in `$XDG_DATA_HOME` if you have set that |

Keys for model providers that you gave to Proxenos stay too. They are in your system's own store: the
Keychain on a Mac, the Secret Service on Linux.
