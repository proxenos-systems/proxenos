section: Changed

- **On Linux `cargo build` needs no Podman or Docker any more.** It no longer builds the image of
  the former container, which proxd stopped using. You still need Podman or Docker to build the
  image that sandboxes run in.
