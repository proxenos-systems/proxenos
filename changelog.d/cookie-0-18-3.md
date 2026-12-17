section: Security

- **`cookie` moves from 0.18.1 to 0.18.3 (GHSA-8wcq-xq25-7fhm, private cookie
  nonces that can repeat in forked processes).** The desktop app's `tauri`,
  `tauri-runtime` and `wry` pull `cookie`. For `proxenos-app --features
  desktop` on all targets, `cargo tree -e features -i cookie` lists only
  `cookie feature "default"`: the `private` and `secure` features are not
  enabled.
