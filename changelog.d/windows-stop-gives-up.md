section: Fixed

- **On Windows, a request to stop a sandbox gives up after 120 seconds when the VM
  helper service does not answer.** The sandbox stays listed as active, and the stop
  can be tried again. A stop that waits behind another one for the same sandbox takes
  that much longer. Before, a stop could wait without end.
