# The daemon's log on a Mac

When "Start the daemon at login" is on in the app's Settings, the Proxenos daemon keeps a log in this folder:

    ~/Library/Logs/Proxenos

To open it, choose Go > Go to Folder in the Finder and paste that line.

| File | What it holds |
| --- | --- |
| `proxd.log` | The newest lines |
| `proxd.log.1` | The lines before those |
| `proxd.last-error.log` | The last error that stopped the daemon, or kept it from opening its log. Look here first if the daemon doesn't start, or if `proxd.log` is missing or gets no new lines. The file stays after the daemon runs again, so check the time in it |

The first two together take at most about 50 MB. Older lines are deleted.

## The log is private

**The log names your machines and the machines you connect to, your relays, network addresses, sites your sandboxes may reach, and files on this Mac. If we ask you for it, send it to us directly. Never paste it into a public issue, chat or forum.**

Proxenos never sends it anywhere. Other accounts on this Mac can't read it, except an administrator's. A backup of your Mac may hold a copy.

## If the folder isn't there

If you turned on "Start the daemon at login" in version 0.31.1 or earlier, the daemon doesn't keep a log yet. Turn the switch off and on again, once:

1. Open Settings in the Proxenos app and find "Launch at login".
2. Turn off "Start the daemon at login". This stops the daemon and ends any running sandbox sessions.
3. Turn it on again. The daemon starts, and the folder appears.

Restarting the Mac doesn't do this for you.
