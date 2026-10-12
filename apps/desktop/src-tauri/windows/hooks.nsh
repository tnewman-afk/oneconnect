; SPDX-License-Identifier: GPL-3.0-only
; Use Tauri's Restart Manager checks on exact installed paths. Stop the UI
; first, so its polling cannot restart the background service during servicing.
; Other OneConnect installations and development/test daemons are unaffected.

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\oneconnect-desktop.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\oneconnect-desktop.exe" "OneConnect"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\binaries\oneconnect-daemon.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\binaries\oneconnect-daemon.exe" "OneConnect background connections"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} ${FileExists} "$INSTDIR\oneconnect-desktop.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\oneconnect-desktop.exe" "OneConnect"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\binaries\oneconnect-daemon.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\binaries\oneconnect-daemon.exe" "OneConnect background connections"
  ${EndIf}
!macroend
