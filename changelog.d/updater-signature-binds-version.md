section: Security

- **Updater signatures now bind the app version.** Each updater tarball is
  signed with its version (`--app-version`), and the app refuses an update
  whose signature names a different version than the manifest announces, or
  none (`requireSignedVersion`). This closes the replay of an older signed
  release under a newer version number before any release has shipped.
