section: Fixed

- **SSH sessions that wait for a machine no longer push each other out when it comes
  back.** If the first connection to it fails, the sessions that waited now share one
  more. Before, each opened its own, and the machine closed all but four.
