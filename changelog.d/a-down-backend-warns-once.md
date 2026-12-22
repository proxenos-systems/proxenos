section: Changed

- **A backend that stays down is logged as a warning once per outage, not once
  per refused request.** Repeats are logged at debug level.
