section: Fixed

- **On Linux, a shared folder that cannot be read to its end now gives the sandbox an error.**
  Before, a listing that had broken off looked complete. A file name of more than 255 bytes no
  longer takes the whole share away from the sandbox; a folder that holds one still cannot be
  listed there.
