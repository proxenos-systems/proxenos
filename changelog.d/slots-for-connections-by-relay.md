section: Changed

- **Connections by relay keep slots of their own.** At most 48 of the 64
  connections that a machine or a coordinator sets up at the same moment can be
  direct ones. A machine gives up one that comes by relay if it is not set up
  after 10 seconds. A single request can then fail and needs another try.
