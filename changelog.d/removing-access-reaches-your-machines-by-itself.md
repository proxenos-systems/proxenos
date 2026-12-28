section: Added

- **Removing a machine or a permission now reaches your machines by itself.** Put the
  new member list and grant set on one machine; the others take them from there when
  they can reach it. The app shows which machines have confirmed them. A machine on an
  older version still needs the files by hand. Every machine of the mesh can then read
  the whole grant set. To stop one from handing files on, set `serve_signed_state =
  false` under `[mesh]`.
