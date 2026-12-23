section: Fixed

- **On Windows, stopping a sandbox gives up after 90 seconds when the VM helper
  service does not answer.** The sandbox stays listed as active, and the stop can be
  tried again. Before, the stop could wait without end.
