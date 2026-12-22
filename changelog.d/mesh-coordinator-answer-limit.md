section: Fixed

- **A mesh coordinator that stops answering no longer holds up a seat.** The
  seat closes that connection after 75 seconds and dials again; before, it
  asked that coordinator nothing more until the connection dropped.
