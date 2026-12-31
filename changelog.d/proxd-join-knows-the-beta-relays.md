section: Changed

- **`proxd join` knows the managed beta relays.** When the join block names a
  coordinator on a managed beta relay, `proxd join` saves the entitlement
  address of the beta. You do not give the address or enter its host name. The
  two files from the phone do not name a coordinator: then `proxd join` prints
  the lines to add for that address. `proxd join` does not set up a machine that
  uses managed beta relays and managed production relays together, or a managed
  beta relay and a coordinator on your own relay. It writes no settings and says
  why.
