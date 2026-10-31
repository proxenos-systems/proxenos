section: Security

- **The desktop app's updater moves off the vulnerable `zip` 4.6.1
  (GHSA-m665-v7pm-7grj).** `tauri-plugin-updater` 2.14.1 with `zip` 9.0.5;
  the Tauri runtime moves to 2.12. The updater verifies an update's signature
  before it unpacks it, and only a Windows build parses zip.
