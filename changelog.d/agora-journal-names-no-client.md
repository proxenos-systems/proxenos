section: Security

- **agora's journal no longer records client addresses or endpoint ids.**
  Log lines carry no span fields, the iroh crates log only errors, and every
  relay access line is at `debug`.
