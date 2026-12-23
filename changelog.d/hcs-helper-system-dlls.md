section: Security

- **The Windows helper no longer uses a DLL or a Windows program that lies beside it.** It takes
  both from the Windows system folder. So Microsoft's C runtime (`VCRUNTIME140.dll`) has to be
  installed in Windows: a copy beside the helper is not enough. An administrator can still turn
  DLL redirection back on for the whole machine in Windows' registry.
