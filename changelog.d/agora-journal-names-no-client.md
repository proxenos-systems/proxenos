section: Security

- **agora's journal no longer records client addresses or endpoint ids.**
  Only agora's own targets log below `error`, and no line prints span fields
  or an identifying field, whatever `RUST_LOG` says.
