section: Changed

- **`/run/proxenos/agent-refusal` keeps every reason an SSH request was refused for, the
  newest first:** one line for each key and reason, so a later refusal no longer hides that
  the operator declined. That line now says not to retry the request or use the key for the
  same destination again.
