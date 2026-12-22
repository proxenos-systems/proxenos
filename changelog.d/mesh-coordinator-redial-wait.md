section: Fixed

- **A seat no longer redials a coordinator about once a second when every
  session is cut short.** The wait between tries now grows to about a minute,
  and the log line for the disconnect says who closed the connection and why.
