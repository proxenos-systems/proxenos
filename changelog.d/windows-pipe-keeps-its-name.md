section: Security

- **On Windows, another user's account can no longer take proxd's pipe names while
  proxd is serving.** proxd gives them up when its shutdown begins. When
  Windows cannot make the next pipe instance, proxd keeps the one it has and
  retries; the client waits and is then served, where it was dropped before.
