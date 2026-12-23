section: Security

- **On Windows, `install-service` and `install-daemon-task` refuse a program that another
  account can change,** itself or through its folder or a folder above it, one that is named by
  way of a link, a junction or a mounted volume, and one on a network share. Name it by its own
  full path, or get it again into a folder of your own. A task that is there
  already is not checked: run `install-daemon-task` again to put a checked one in its place.
