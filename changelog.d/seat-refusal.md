section: Security

- **A seat leaves a dial that a relay attributes to a non-member unanswered,**
  before the handshake, so a device the seat does not admit gets none of its
  address candidates through a shared relay (release-readiness t8/11). Each
  seat is protected once it runs this release. Two limits remain: a device
  that dials the seat directly, already holding one of its addresses, can
  still be sent the others, public ones included (owed t8/13); and a prober on
  the seat's relay can still tell the seat is online (owed t8/15).
