section: Fixed

- **proxd uses far less memory for large inference requests.** It checks the
  request body without building a tree of it, which could take many times the
  body's size. Nested values now reach the backend exactly as the client sent
  them.
