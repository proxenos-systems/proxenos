section: Security

- **A seat leaves a dial that a relay attributes to a non-member unanswered,**
  before the handshake, so a device the seat does not admit gets none of its
  address candidates through a shared relay (release-readiness t8/11). Each
  seat is protected once it runs this release. Two limits remain: a device
  that dials the seat directly needs only one of its addresses and its port:
  it learns the seat's endpoint id in the handshake and can still be sent the
  others, public ones included (owed t8/13); and a prober on the seat's relay
  can still tell the seat is online (owed t8/15). A member's relay dial to a
  seat that has not yet installed the membership that adds it is also left
  unanswered: within the same dial a later retransmit can connect, and past it the
  dialer waits out its redial backoff, where it used to be refused and redial
  at once (owed t8/18).
