section: Fixed

- **Closing the app's launch dialog early cancels the launch.** A launch that
  the daemon has already begun runs on and shows in the list. "Launch &
  attach" also opens its terminal when you come back from another page, unless
  another terminal is open. If a dialog is open when the launch ends, the
  terminal does not open. Use Attach in the sandbox's row.
