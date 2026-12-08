# T13w — the cite sweep into the release-readiness README

The sweep behind owed t13/48's corrected cite and the other cites its shift moved
(rr-856-delta-routing-1, rr-tooling-h1-1).

- `method/cite-sweep.py`: the read-only script that lists every line cite into
  `docs/prds/release-readiness/README.md` and where its cited lines are at the base.
- `cite-sweep-hits.txt`: the script's output, one line per cite, with the run's base and the shift's start.
- `cite-sweep-classes.tsv`: the class of every line of the hits file, in the same order, each read
  in the cite's own sentence; its header defines the classes.
