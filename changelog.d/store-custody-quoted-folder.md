section: Fixed

- **On Windows, the `icacls` commands in the state-directory refusal now quote the folder and
  each grant,** so each pastes whole into `cmd` and PowerShell, also when the path holds a space.
