section: Changed

- **A hosted relay now limits how many connections one mesh may hold.** A mesh
  may hold 512 connections on a hosted relay and one machine 8. A machine at its
  limit keeps its newest connections. A machine that finds its mesh full is
  refused, and tries again by itself.
