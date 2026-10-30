section: Changed

- **Recipes and network grants may no longer name `localhost`.** Registering,
  updating or issuing a destination that is `localhost`, a name under it, or a
  loopback or link-local address literal is refused. A stored row still lists,
  survives edits elsewhere, and is refused when it would connect.
