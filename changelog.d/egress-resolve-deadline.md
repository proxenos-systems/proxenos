section: Fixed

- **An egress name that does not resolve within 30 seconds is refused.** The
  sandbox gets `502 Bad Gateway`, and the attempt is recorded as
  `dns_resolution_failed`, as for any name that does not resolve. Before, the
  sandbox waited for the host's own DNS timeout, which can be two minutes.
