section: Changed

- **On Linux proxd no longer needs `libseccomp`:** neither `libseccomp.so.2` to run nor its
  headers to build. The AppImage no longer carries an AppArmor profile. If you loaded the
  earlier one, you can remove it: `sudo apparmor_parser -R /etc/apparmor.d/proxd`, then
  `sudo rm /etc/apparmor.d/proxd`.
