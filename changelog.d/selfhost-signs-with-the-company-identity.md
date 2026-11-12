section: Changed

- **`selfhost` signs macOS builds with the company Developer ID by default.**
  A Mac without it fails at the sign step before anything is swapped: import it,
  or set a non-empty `PROXD_SIGN_ID`, which always wins.
