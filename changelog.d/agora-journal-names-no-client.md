section: Security

- **agora's journal no longer records client addresses or endpoint ids.**
  Only agora's own targets log below `error`, and a line prints no span field
  and only allow-listed, identity-free fields, whatever `RUST_LOG` says.
