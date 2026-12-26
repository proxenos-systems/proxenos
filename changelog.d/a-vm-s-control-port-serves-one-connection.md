section: Security

- **On the VM tiers, proxd serves a sandbox's control port one connection at a time.** The
  first message may hold at most 4 KiB, and connections after the handshake are dropped
  unread.
