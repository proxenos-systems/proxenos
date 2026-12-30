section: Changed

- **A mesh connection attempt that fails keeps its handshake slot for 3 seconds.**
  While all 64 slots of an endpoint are held, a new attempt gets no answer and
  is sent again by itself. Another machine at the same address may have to wait.
