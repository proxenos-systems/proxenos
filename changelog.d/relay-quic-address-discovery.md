section: Changed

- **The relay answers QUIC address discovery on UDP 7842 whenever
  `[relay.tls]` is set,** so members on different networks can learn the
  public address they need to connect directly; before, a seat behind an IPv4
  NAT offered a public address only when its router granted a port mapping.
  Once a relay a seat uses serves QUIC address discovery, which an agora relay
  does only after it is redeployed from this release with `[relay.tls]` set
  and UDP 7842 open, the addresses the seat advertises include its public
  address and port. A device learns those addresses as soon as its connection
  to the seat completes the handshake, which is before the seat refuses a
  non-member. Any device that knows the seat's endpoint id and can reach the
  seat, through a relay the seat uses that admits that device or on the same
  local network, can learn them this way; endpoint ids are known to current
  and former members, to the relay's operator, to devices on the local network
  of a seat that announces itself, and to anyone holding a record that lists
  them. Two cases are realistic: a removed member, whose old membership
  snapshots list every member's endpoint id; and a device that has shared a
  local network with a seat that announces itself, which a seat does by
  default on every platform except macOS. How long a relay still admits a
  removed member's device depends on what the relay holds: a relay that keeps
  no membership and checks admission only at connect (the free relay tier)
  admits the device until its certificate expires; a relay that holds the
  mesh's membership disconnects it once it installs the snapshot that removes
  it, unless it also serves another mesh the device belongs to.
