section: Changed

- **A direct recipe can no longer reach a model server on the host's
  loopback.** Its base URL's destination is refused at registration, and a
  name resolving to loopback is refused at connect. Use the broker, or bind
  the server on the host's LAN address and set the destination's private opt-in.
