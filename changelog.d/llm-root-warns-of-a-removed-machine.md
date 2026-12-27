section: Changed

- **LLM Root names the machine that last held an endpoint or key.** When a request adds a
  machine, or changes a machine's endpoint or key, and another machine held the new value
  before, the review names that machine and says whether it changed or was removed, in this
  request or in an earlier one. The app keeps this history from the first request that you
  sign after this update. Where the review names no machine, it tells you if older keys are
  not on record. If an older version of the app signs once in between, the history starts
  again. The app now also refuses a request in which one machine's endpoint is another
  machine's capability key.
