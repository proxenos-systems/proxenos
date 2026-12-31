section: Changed

- **A mesh connection starts with room for 64 KiB of unread data and one stream.**
  Once the peer is let in, it has 32 MiB and 100 streams, as before. Of two requests
  sent at once on a new connection, the second can wait one round trip, once.
