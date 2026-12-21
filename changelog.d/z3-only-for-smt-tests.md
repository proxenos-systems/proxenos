section: Changed

- **Building from source no longer needs Z3.** `libz3` is needed only to run the
  prover's SMT tests (`--features proxenos-prover/smt`), which the full gate and CI do.
