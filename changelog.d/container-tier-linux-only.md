section: Changed

- **On macOS and Windows a request for the container tier is now refused; it used to run the VM.** A
  recipe saved as a container recipe there no longer launches: open it in the app, turn on Require
  virtualized and save, or register it again with `--tier virtualized`.
