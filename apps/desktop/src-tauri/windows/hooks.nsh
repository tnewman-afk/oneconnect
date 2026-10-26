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

; Allow other devices to reach the background service on private networks.
; This needs an elevated installer; a per-user install skips it and Windows
; asks once when the service first listens. Public networks stay closed.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec 'netsh advfirewall firewall delete rule name="OneConnect" program="$INSTDIR\binaries\oneconnect-daemon.exe"'
  nsExec::Exec 'netsh advfirewall firewall add rule name="OneConnect" dir=in action=allow program="$INSTDIR\binaries\oneconnect-daemon.exe" protocol=TCP localport=45454-45463 profile=private,domain enable=yes'
  nsExec::Exec 'netsh advfirewall firewall add rule name="OneConnect discovery" dir=in action=allow program="$INSTDIR\binaries\oneconnect-daemon.exe" protocol=UDP localport=5353 profile=private,domain enable=yes'
  ; File Explorer › Send to › OneConnect: Windows appends the selected files.
  CreateShortCut "$SENDTO\OneConnect.lnk" "$INSTDIR\oneconnect-desktop.exe" "--send" "$INSTDIR\oneconnect-desktop.exe" 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::Exec 'netsh advfirewall firewall delete rule name="OneConnect" program="$INSTDIR\binaries\oneconnect-daemon.exe"'
  nsExec::Exec 'netsh advfirewall firewall delete rule name="OneConnect discovery" program="$INSTDIR\binaries\oneconnect-daemon.exe"'
  Delete "$SENDTO\OneConnect.lnk"
!macroend
