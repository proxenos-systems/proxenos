section: Security

- **The local inference endpoint now asks for a key, on existing installs
  too.** Your apps get a `401` until you give them the key: copy it in Settings,
  or run `proxd http-key`. With `http_listen_require_key = false` any account on
  the computer can use your models, as before.
