section: Fixed

- **A coordinator now limits how long it waits for one peer.** In single-mesh
  mode, reading a request and writing its answer get 30 seconds each, as in
  hosted mode once a connection has named its mesh; in both modes, so does a
  notice. It closes a connection that passes the limit. In single-mesh mode,
  agora checks the member list again before it answers.
