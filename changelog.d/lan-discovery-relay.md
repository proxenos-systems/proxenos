section: Security

- **A seat no longer takes a relay from LAN discovery, or announces its own
  there.** A LAN message could send a connection through a relay outside your
  signed list. A machine that answers on no direct address now needs its
  `relay_url` in its config entry, or, with no entry, a coordinator that lists
  it.
