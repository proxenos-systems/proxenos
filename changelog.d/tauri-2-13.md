section: Security

- **The desktop app moves to Tauri 2.13.** On Linux that replaces `glib` 0.18, which has an
  unsound iterator (RUSTSEC-2024-0429). No use of it was found in the app.
