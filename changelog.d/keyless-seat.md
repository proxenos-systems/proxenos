section: Security

- **A machine whose mesh certificate has no capability key now opens connections
  for coordination only.** It closes the others that it opened, and no grant
  applies on it, until a new member list gives it a key.
