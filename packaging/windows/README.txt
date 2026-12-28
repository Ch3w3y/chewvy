Chewvy for Windows (portable zip)
=================================

Unpack the zip anywhere and run chewvy.exe. Keep every file in the same
folder: chewvy.exe loads libmpv-2.dll and the other DLLs from its own folder.

Requirements
------------

- Windows 10 or 11, 64-bit.
- A graphics driver with OpenGL 2.1 (or OpenGL ES 2.0) and Vulkan
  support. The bundled mpv (libmpv-2.dll) needs the Vulkan loader,
  vulkan-1.dll, which the graphics driver installs into System32. It is deliberately not in this zip: a
  private copy could hide the driver's own. If it is missing, Chewvy shows a
  message naming the missing file when it starts. Install or update the
  driver for your GPU from its vendor (AMD, Intel or NVIDIA). Virtual
  machines and remote desktop sessions often have no such driver.

Where things are kept
---------------------

- Settings:     %APPDATA%\chewvy
- Sign-ins:     Windows Credential Manager (generic credentials whose
                names start with chewvy:)
- Logs:         %LOCALAPPDATA%\chewvy\logs\chewvy.log, plus crash-*.txt
                reports after a crash. The installer, when used instead of
                this zip, adds installer.log there, which records whether it
                found vulkan-1.dll.

Run chewvy-cli.exe status in a terminal for a short JSON report of the
native libraries this copy was built with; attach it to a bug report
together with the log.

More: https://github.com/Ch3w3y/chewvy (docs/INSTALL.md and
docs/TROUBLESHOOTING.md).
