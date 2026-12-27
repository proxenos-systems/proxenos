section: Security

- **A machine whose mesh certificate has no capability key now opens connections
  for coordination only.** It closes the others that it opened. A grant no longer
  applies when either machine has no key, so the machine without one also closes
  the SSH-agent connections that other machines opened to it, and their SSH
  connections unless its SSH setting is `audit`. To end this, give the machine a
  key and sign its membership again.
