section: Fixed

- **An SSH-agent forward recovers sooner after a network move.** When the
  connection to the other seat has gone silent, the seat dials a new one after
  10 seconds. Before, it waited 30 seconds or more, and could then fail without
  dialing. Other agent streams on the silent connection end.
