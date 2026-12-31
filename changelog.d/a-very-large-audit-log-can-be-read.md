section: Fixed

- **A very large audit log can be read again.** A read that does not fit one answer ends early and
  says that more follows. The test client's `query-audit` then exits with 3 and says where to go on.
