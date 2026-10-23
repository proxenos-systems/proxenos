section: Changed

- **proxd now refuses to start when its mesh snapshot or grant set exists
  but cannot be read**, on every platform; only an absent file still means
  "none yet". On Windows, a file another process holds open is retried for
  about a second first.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
