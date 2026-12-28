; Chewvy installer for Windows. Built by build-installer.sh, which passes
; VERSION, STAGE (the directory to install), OUTFILE and FILELIST (generated
; install and uninstall file lists) on the makensis command line.
;
; Per-user install: no administrator rights, files under the user's own
; Programs folder, registry entries under HKCU only.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define APP "Chewvy"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chewvy"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Chewvy"
InstallDirRegKey HKCU "Software\Chewvy" "InstallDir"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "chewvy.ico"
!define MUI_UNICON "chewvy.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\chewvy.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP}"

!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!include "${FILELIST}"

Section "Install"
  SetOutPath "$INSTDIR"
  !insertmacro InstallFiles
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\chewvy.exe" "" "$INSTDIR\chewvy.ico"

  WriteRegStr HKCU "Software\Chewvy" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Chewvy contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/Ch3w3y/chewvy"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\chewvy.ico"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; The bundled mpv imports the Vulkan loader, which only a graphics driver
  ; installs. An interactive install says so now. A silent one (/S, which is
  ; how the in-app updater runs this) must not stop on a dialog nobody sees,
  ; so it only records the outcome in installer.log next to the app's own
  ; logs; Chewvy itself checks that libmpv loads when it starts and names the
  ; missing file in a message, so the user still learns about it.
  StrCpy $1 "found"
  IfFileExists "$WINDIR\Sysnative\vulkan-1.dll" vulkan_checked
  IfFileExists "$SYSDIR\vulkan-1.dll" vulkan_checked
  StrCpy $1 "missing"
  vulkan_checked:
  Call WriteInstallerLog
  StrCmp $1 "found" vulkan_done
  IfSilent vulkan_done
  MessageBox MB_OK|MB_ICONEXCLAMATION "No Vulkan runtime (vulkan-1.dll) was found on this PC. ${APP} needs one to start: install or update your graphics driver."
  vulkan_done:
SectionEnd

; Append one line to %LOCALAPPDATA%\chewvy\logs\installer.log (the folder the
; app writes chewvy.log to): the time, the version, silent or not, where it
; installed, and whether vulkan-1.dll was found ($1). Best effort: a log that
; cannot be written never fails the install.
Function WriteInstallerLog
  Push $0
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  StrCpy $8 "interactive"
  IfSilent 0 +2
    StrCpy $8 "silent"
  ${GetTime} "" "L" $2 $3 $4 $5 $6 $7 $0
  CreateDirectory "$LOCALAPPDATA\chewvy\logs"
  ClearErrors
  FileOpen $0 "$LOCALAPPDATA\chewvy\logs\installer.log" a
  IfErrors log_done
  FileSeek $0 0 END
  FileWrite $0 "$4-$3-$2 $6:$7 ${APP} ${VERSION} installer ($8) into $INSTDIR: vulkan-1.dll $1"
  StrCmp $1 "found" log_line_end
  FileWrite $0 " - ${APP} needs a graphics driver with Vulkan support: install or update it"
  log_line_end:
  FileWrite $0 "$\r$\n"
  FileClose $0
  log_done:
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $0
FunctionEnd

Section "Uninstall"
  ; Only the files this installer put there are removed, so a folder the user
  ; shares with something else is left alone. Settings and sign-ins under
  ; %APPDATA%\chewvy are kept.
  !insertmacro UninstallFiles
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Chewvy"
SectionEnd
